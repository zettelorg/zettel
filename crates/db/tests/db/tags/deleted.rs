//! What becomes of the pages, of search and of the people when a tag is deleted.

use std::collections::BTreeSet;

use anyhow::Result;
use zettel_api::{AuditAction, BlockColor, Grantee, PartOf};
use zettel_test_support::fixtures::{Tags, Tree};

use super::{ids, read_all_again, tagged, told_of_a_tag, touched};
use crate::tree::support::{Stage, VIEW};

/// Search reads the pages again that it was on, because they were found by what it is called. Nobody else has to: there
/// may be a hundred thousand.
#[tokio::test]
async fn a_deleted_tag_is_on_no_page_and_only_search_reads_those_pages_again() -> Result<()> {
    let (stage, tags) = tagged().await?;
    let Stage {
        db, pages, admin, ..
    } = &stage;
    let mut known = BTreeSet::new();
    touched(&stage, &mut known).await?;
    let mut signals = db.signals();
    db.delete_tag(admin, tags.internal).await?;
    assert_eq!(told_of_a_tag(&mut signals)?, [pages.team.list]);
    let child = db.page_access(&stage.member, pages.child, VIEW).await?;
    assert_eq!(ids(&db.tags_on_page(&child).await?), [tags.read_me]);
    // The admin cannot see the page with this one.
    db.delete_tag(admin, tags.personnel).await?;
    assert_eq!(told_of_a_tag(&mut signals)?, [pages.restricted_list]);
    let hidden = db.page_access(&stage.member, pages.restricted, VIEW);
    assert_eq!(db.tags_on_page(&hidden.await?).await?, []);
    assert_eq!(touched(&stage, &mut known).await?, BTreeSet::new());
    read_all_again(&stage).await?;
    let had = [pages.child, pages.trashed, pages.restricted];
    assert_eq!(touched(&stage, &mut known).await?, had.into());

    // It cannot be brought back, so it is written down who did it.
    let log = db.audit(admin, PartOf::default()).await?.items;
    let log = log.iter().map(|entry| {
        let by = entry.actor.as_ref().map(|actor| actor.user_id);
        let subject = entry.subject.as_deref().unwrap_or_default();
        let name = entry.detail.as_deref().unwrap_or_default();
        (entry.action, by, subject, name)
    });
    let by = Some(stage.world.a.admin.id);
    let (personnel, internal) = (tags.personnel.0.to_string(), tags.internal.0.to_string());
    let expected = [
        (AuditAction::TagDeleted, by, personnel.as_str(), "Personnel"),
        (AuditAction::TagDeleted, by, internal.as_str(), "internal"),
    ];
    assert_eq!(log.collect::<Vec<_>>(), expected);
    // Whoever deletes one twice changes nothing.
    let mut signals = db.signals();
    db.delete_tag(admin, tags.internal).await?;
    assert!(signals.try_recv().is_err());
    assert_eq!(db.audit(admin, PartOf::default()).await?.items.len(), 2);
    stage.close().await
}

/// They see the page in the trash, and with it the tag.
#[tokio::test]
async fn whoever_knows_a_tag_only_from_the_trash_is_told_of_its_end() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    let tree = Tree::new(&stage.test_db, a);
    let page = tree.page(pages.team.top(), "Shopping").await?;
    let list = tree.extend(page).await?;
    let guest = Grantee::User {
        user_id: a.guest.id,
    };
    tree.grant(list, guest, VIEW).await?;
    let tags = Tags::new(&stage.test_db, a).await?;
    let on = [page, pages.root];
    let tag = tags.tag("Soup", BlockColor::Rose, &on).await?;
    db.trash_page(&stage.owner, page).await?;

    let known = db.tags(&stage.guest).await?;
    assert_eq!(ids(&known), [tag]);
    let mut signals = db.signals();
    db.delete_tag(&stage.admin, tag).await?;
    let mut lists = [list, pages.team.list];
    lists.sort_unstable();
    assert_eq!(told_of_a_tag(&mut signals)?, lists);
    assert_eq!(db.tags(&stage.guest).await?, []);
    stage.close().await
}

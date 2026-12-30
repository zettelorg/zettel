//! Putting tags on pages, and taking them off.

use std::collections::BTreeSet;

use anyhow::Result;
use zettel_api::{ApiErrorCode, Grantee, PageId, TagId};
use zettel_db::Scope;
use zettel_test_support::fixtures::{PageWorld, TagWorld, Tree};

use super::{ids, new, tagged, touched};
use crate::support::refused_as;
use crate::tree::support::{EDIT, Stage, VIEW, announced, refusal, same_list};

async fn tags_of(stage: &Stage, reader: &Scope, page: PageId) -> Result<Vec<TagId>> {
    let access = stage.db.page_access(reader, page, VIEW).await?;
    Ok(ids(&stage.db.tags_on_page(&access).await?))
}

#[tokio::test]
async fn a_tag_is_put_on_a_page_and_taken_off() -> Result<()> {
    let (stage, tags) = tagged().await?;
    let Stage {
        db, pages, member, ..
    } = &stage;
    let (page, tag) = (pages.root, tags.unused);
    let date = "SELECT updated_at::text FROM pages WHERE id = $1::uuid";
    let date = async || stage.test_db.texts(date, &[&page.0.to_string()]).await;
    let edited = date().await?;
    let mut known = BTreeSet::new();
    touched(&stage, &mut known).await?;
    let mut signals = db.signals();
    let heard = [same_list(pages.team.list, &[page])];
    for (is_on, expected) in [(true, vec![tag]), (false, vec![])] {
        // The second time nothing is left to do.
        for is_first in [true, false] {
            let told = if is_on {
                db.tag_page(member, page, tag).await?
            } else {
                db.untag_page(member, page, tag).await?
            };
            assert_eq!(tags_of(&stage, member, page).await?, expected);
            // The answer says it by name, and what was there before if that was something else.
            assert_eq!((told.id, told.tags.len()), (page, expected.len()));
            assert_eq!(told.was.is_some(), is_first);
            let touched = touched(&stage, &mut known).await?;
            if is_first {
                assert_eq!(announced(&mut signals)?, heard);
                assert_eq!(touched, BTreeSet::from([page]));
            } else {
                assert!(signals.try_recv().is_err(), "somebody was told");
                assert_eq!(touched, BTreeSet::new());
            }
        }
    }
    assert_eq!(date().await?, edited, "a tag is no edit of the page");
    stage.close().await
}

#[tokio::test]
async fn two_people_put_different_tags_on_a_page_at_once() -> Result<()> {
    let (stage, tags) = tagged().await?;
    let (db, page) = (&stage.db, stage.pages.root);
    tokio::try_join!(
        db.tag_page(&stage.member, page, tags.unused),
        db.tag_page(&stage.owner, page, tags.internal),
        db.tag_page(&stage.admin, page, tags.internal),
    )?;
    let both = [tags.internal, tags.unused];
    assert_eq!(tags_of(&stage, &stage.owner, page).await?, both);
    stage.close().await
}

#[tokio::test]
async fn it_takes_a_page_to_edit_and_a_tag_that_is_there() -> Result<()> {
    let (stage, tags) = tagged().await?;
    let elsewhere = PageWorld::create(&stage.test_db, &stage.world.b).await?;
    let foreign = TagWorld::create(&stage.test_db, &stage.world.b, &elsewhere).await?;
    let (pages, tag) = (&stage.pages, tags.unused);
    for (who, page, tag, code) in [
        // The guest may only comment.
        (
            &stage.guest,
            pages.extended,
            tags.read_me,
            ApiErrorCode::Forbidden,
        ),
        (
            &stage.guest,
            pages.root,
            tags.read_me,
            ApiErrorCode::NotFound,
        ),
        (&stage.owner, pages.restricted, tag, ApiErrorCode::NotFound),
        (&stage.owner, elsewhere.root, tag, ApiErrorCode::NotFound),
        (&stage.member, pages.trashed, tag, ApiErrorCode::PageTrashed),
    ] {
        let tagged = stage.db.tag_page(who, page, tag).await;
        assert_eq!(refused_as(tagged), Some(code), "{page:?}");
        let untagged = stage.db.untag_page(who, page, tag).await;
        assert_eq!(refused_as(untagged), Some(code), "{page:?}");
    }
    for unknown in [foreign.unused, TagId::generate()] {
        let tagged = stage.db.tag_page(&stage.member, pages.root, unknown).await;
        assert_eq!(refused_as(tagged), Some(ApiErrorCode::NotFound));
        let page = pages.root;
        stage.db.untag_page(&stage.member, page, unknown).await?;
    }
    let count = "SELECT count(*)::text FROM property_values WHERE workspace_id = $1::uuid";
    let workspace = stage.world.a.id.0.to_string();
    let count = stage.test_db.texts(count, &[&workspace]).await?;
    assert_eq!(count, [Some("5".to_owned())], "as at the beginning");
    stage.close().await
}

/// A guest who may edit a page must not find out by it which other tags there are.
#[tokio::test]
async fn a_tag_that_somebody_cannot_know_of_is_not_there_for_them() -> Result<()> {
    let (stage, tags) = tagged().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    let page = Tree::new(&stage.test_db, a)
        .page(pages.team.top(), "Shopping")
        .await?;
    let tree = Tree::new(&stage.test_db, a);
    let list = tree.extend(page).await?;
    let guest = Grantee::User {
        user_id: a.guest.id,
    };
    tree.grant(list, guest, EDIT).await?;
    let program = stage.program_for(pages.team.id).await?;
    let nothing = TagId::generate();
    for (who, page, hidden) in [
        (&stage.guest, page, tags.internal),
        // On a page of the space that the program cannot open, like all that stand alone.
        (&program, pages.root, tags.personnel),
    ] {
        let unknown = refusal(db.tag_page(who, page, nothing).await);
        assert!(unknown.is_some());
        assert_eq!(refusal(db.tag_page(who, page, hidden).await), unknown);
        db.untag_page(who, page, hidden).await?;
        // They know this one from a page that they can read.
        db.tag_page(who, page, tags.read_me).await?;
        assert_eq!(tags_of(&stage, who, page).await?, [tags.read_me]);
        db.untag_page(who, page, tags.read_me).await?;
    }
    stage.close().await
}

/// It is gone while somebody is about to put it on a page.
#[tokio::test]
async fn a_tag_and_its_end_at_the_same_time() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, page) = (&stage.db, stage.pages.root);
    for number in 0..10 {
        let new = new(&format!("T{number}"))?;
        let tag = db.create_tag(&stage.member, &new).await?.id;
        let (tagged, deleted) = tokio::join!(
            db.tag_page(&stage.member, page, tag),
            db.delete_tag(&stage.admin, tag)
        );
        deleted?;
        if tagged.is_err() {
            assert_eq!(refused_as(tagged), Some(ApiErrorCode::NotFound));
        }
        assert_eq!(tags_of(&stage, &stage.member, page).await?, []);
    }
    stage.close().await
}

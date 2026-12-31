//! Tags that are put on several pages and taken off them by name, and those of a new page.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result};
use zettel_api::{
    ApiErrorCode, BlockColor, Grantee, MOST_TAGS_ON_A_PAGE, NewPlace, PageDraft, PageId,
    PagesTagging, TagPages, TaggedPages,
};
use zettel_db::{DbError, Named, Refusal, Scope, WorkspaceSignal};
use zettel_test_support::fixtures::{Tags, Tree};

use super::{name, tagged, touched};
use crate::support::refused_as;
use crate::tree::support::{EDIT, Stage, announced, new, same_list};

fn change(pages: &[PageId], add: &[&str], remove: &[&str]) -> Result<PagesTagging> {
    let names = |texts: &[&str]| texts.iter().map(|text| name(text)).collect::<Result<_>>();
    Ok(PagesTagging::try_from(TagPages {
        page_ids: pages.to_vec(),
        add: names(add)?,
        remove: names(remove)?,
    })?)
}

/// The names of the tags of each page, and of those that it had if they were others.
fn told(tagged: &TaggedPages) -> Vec<(Vec<&str>, Option<Vec<&str>>)> {
    let pages = tagged.pages.iter().map(|page| {
        let was = page.was.as_ref();
        (
            page.tags.iter().map(|tag| tag.as_str()).collect(),
            was.map(|was| was.iter().map(|tag| tag.as_str()).collect()),
        )
    });
    pages.collect()
}

fn unknown<T>(result: Result<T, DbError>) -> Option<(Named, Refusal)> {
    match result {
        Err(DbError::RefusedNamed { refusal, named }) => Some((named, refusal)),
        Ok(_)
        | Err(
            DbError::Refused(_)
            | DbError::Constraint { .. }
            | DbError::Unavailable(_)
            | DbError::OutcomeUnknown(_)
            | DbError::Internal(_),
        ) => None,
    }
}

/// A name is the tag that is there, whatever its case and its accents, and any other makes one.
#[tokio::test]
async fn names_are_put_on_all_pages_and_taken_off_all() -> Result<()> {
    let (stage, _) = tagged().await?;
    let Stage {
        db, pages, member, ..
    } = &stage;
    let mut known = BTreeSet::new();
    touched(&stage, &mut known).await?;
    let mut signals = db.signals();
    let both = [pages.root, pages.child, pages.root];
    let wanted = change(&both, &["READ ME", "Cafe\u{301}", "CAFE"], &["Internal"])?;
    let tagged = db.tag_pages(member, &wanted).await?;
    let now = vec!["Café", "Read me"];
    let expected = [
        (now.clone(), Some(vec![])),
        (now.clone(), Some(vec!["internal", "Read me"])),
    ];
    assert_eq!(told(&tagged), expected);
    let ids: Vec<_> = tagged.pages.iter().map(|page| page.id).collect();
    assert_eq!(ids, both[..2]);
    // There is a new tag, and two pages are to be read again.
    assert_eq!(
        announced(&mut signals)?,
        [
            WorkspaceSignal::TagsChanged(Vec::new()),
            same_list(pages.team.list, &both[..2])
        ]
    );
    let read_again = touched(&stage, &mut known).await?;
    assert_eq!(read_again, BTreeSet::from([pages.root, pages.child]));

    // The same once more changes nothing, nor does it to take off what nobody has heard of.
    let again = change(&both, &["cafè"], &["internal", "No such tag"])?;
    let tagged = db.tag_pages(member, &again).await?;
    assert_eq!(told(&tagged), [(now.clone(), None), (now, None)]);
    assert_eq!(touched(&stage, &mut known).await?, BTreeSet::new());
    stage.close().await
}

/// None of the pages has a tag afterwards that the name can mean, and only then: with its own accents it means one.
#[tokio::test]
async fn a_name_that_means_two_tags_takes_off_both() -> Result<()> {
    let (stage, _) = tagged().await?;
    let (db, member, page) = (&stage.db, &stage.member, stage.pages.root);
    let made = Tags::new(&stage.test_db, &stage.world.a).await?;
    for text in ["Cafe", "Café"] {
        made.tag(text, BlockColor::Blue, &[page]).await?;
    }
    let tagged = db
        .tag_pages(member, &change(&[page], &[], &["café"])?)
        .await?;
    let had = vec!["Cafe", "Café"];
    assert_eq!(told(&tagged), [(vec!["Cafe"], Some(had.clone()))]);
    db.tag_pages(member, &change(&[page], &["Café"], &[])?)
        .await?;
    let tagged = db
        .tag_pages(member, &change(&[page], &[], &["cafè"])?)
        .await?;
    assert_eq!(told(&tagged), [(vec![], Some(had))]);
    // To put on, one is enough.
    let tagged = db
        .tag_pages(member, &change(&[page], &["cafè"], &[])?)
        .await?;
    assert_eq!(tagged.pages[0].tags.len(), 1);
    stage.close().await
}

#[tokio::test]
async fn a_tag_is_not_put_on_and_taken_off_at_once() -> Result<()> {
    let (stage, _) = tagged().await?;
    let (db, member, page) = (&stage.db, &stage.member, stage.pages.root);
    for (add, remove) in [("Read me", "read ME"), ("New", "new")] {
        let wanted = change(&[page], &[add], &[remove])?;
        let refused = db.tag_pages(member, &wanted).await;
        assert_eq!(refused_as(refused), Some(ApiErrorCode::BadRequest));
    }
    let tags = db.tags(member).await?;
    assert!(tags.iter().all(|tag| tag.name.as_str() != "New"));
    stage.close().await
}

/// A page that everybody in the team can read, and that the guest may edit.
async fn for_the_guest(stage: &Stage) -> Result<PageId> {
    let a = &stage.world.a;
    let tree = Tree::new(&stage.test_db, a);
    let page = tree.page(stage.pages.team.top(), "Shopping").await?;
    let list = tree.extend(page).await?;
    let user_id = a.guest.id;
    tree.grant(list, Grantee::User { user_id }, EDIT).await?;
    Ok(page)
}

/// A guest, and a program for one space, use the tags that they see. Of any other name they hear the same, whether there
/// is such a tag or not.
#[tokio::test]
async fn whoever_cannot_make_a_tag_is_told_which_name_is_unknown() -> Result<()> {
    let (stage, _) = tagged().await?;
    let (db, shared) = (&stage.db, for_the_guest(&stage).await?);
    let program = stage.program_for(stage.pages.team.id).await?;
    let place = NewPlace::last_in(stage.pages.team.top());
    // A program for one space cannot edit a page that more people read than the space.
    for (who, page, hidden) in [
        (&stage.guest, shared, "internal"),
        (&program, stage.pages.root, "Personnel"),
    ] {
        for text in [hidden, "No such tag"] {
            let wanted = change(&[page], &["read me", text], &[])?;
            let refused = unknown(db.tag_pages(who, &wanted).await);
            let name = name(text)?;
            let named = Named::Tag { name, field: "add" };
            assert_eq!(refused.context("it is there")?.0, named);
        }
        let wanted = change(&[page], &["read me"], &["Read me too"])?;
        let tagged = db.tag_pages(who, &wanted).await?;
        assert_eq!(told(&tagged)[0].0, ["Read me"]);
        db.tag_pages(who, &change(&[page], &[], &["READ ME"])?)
            .await?;
    }
    let with = PageDraft {
        tags: vec![name("Personnel")?],
        ..new(place, "List")?
    };
    let refused = unknown(db.create_page(&program, &with).await);
    let (named, why) = refused.context("it is made")?;
    assert_eq!(why.code, ApiErrorCode::NotFound);
    assert_eq!(named.field(), "tags");
    assert!(
        !stage
            .titles(stage.pages.team.top())
            .await?
            .contains(&"List".to_owned())
    );
    stage.close().await
}

/// The refusal names the page, and no other page has the tag either.
#[tokio::test]
async fn all_pages_get_a_tag_or_none() -> Result<()> {
    let (stage, _) = tagged().await?;
    let Stage {
        db, pages, member, ..
    } = &stage;
    let missing = PageId::generate();
    for (page, why) in [
        (pages.trashed, Refusal::PAGE_TRASHED),
        (pages.orphaned, Refusal::NO_PAGE),
        (missing, Refusal::NO_PAGE),
    ] {
        let wanted = change(&[pages.root, page], &["New"], &[])?;
        let refused = unknown(db.tag_pages(member, &wanted).await);
        assert_eq!(refused, Some((Named::Unfit(vec![page]), why)));
    }
    let tags: Vec<_> = (0..MOST_TAGS_ON_A_PAGE)
        .map(|it| format!("T{it}"))
        .collect();
    let tags: Vec<_> = tags.iter().map(String::as_str).collect();
    let full = change(&[pages.root], &tags, &[])?;
    let tagged = db.tag_pages(member, &full).await?;
    assert_eq!(tagged.pages[0].tags.len(), MOST_TAGS_ON_A_PAGE);
    let two = [pages.extended, pages.root];
    let refused = unknown(db.tag_pages(member, &change(&two, &["T"], &[])?).await);
    let (page, why) = refused.context("it has 101")?;
    assert_eq!(
        (page, why.code),
        (Named::Unfit(vec![pages.root]), ApiErrorCode::Conflict)
    );
    // One goes for another.
    let swap = change(&[pages.root], &["T"], &["t0"])?;
    let tagged = db.tag_pages(member, &swap).await?;
    assert_eq!(tagged.pages[0].tags.len(), MOST_TAGS_ON_A_PAGE);
    stage.close().await
}

/// A new page has its tags from the start, by the same names.
#[tokio::test]
async fn a_page_is_made_with_tags() -> Result<()> {
    let (stage, _) = tagged().await?;
    let (db, member): (_, &Scope) = (&stage.db, &stage.member);
    let place = NewPlace::last_in(stage.pages.team.top());
    let draft = PageDraft {
        tags: vec![name("Garden")?, name("READ ME")?, name("garden")?],
        ..new(place, "Beds")?
    };
    let made = db.create_page_with(member, &draft, None).await?;
    let tags: Vec<_> = made.tags.iter().map(|tag| tag.as_str()).collect();
    assert_eq!(tags, ["Garden", "Read me"]);
    let untagged = new(place, "None")?;
    let made = db.create_page_with(member, &untagged, None).await?;
    assert_eq!(made.tags, []);
    stage.close().await
}

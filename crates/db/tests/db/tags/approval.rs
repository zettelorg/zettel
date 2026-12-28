//! What a person reads before a program changes tags, as facts.

use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use zettel_api::{BlockColor, Grantee, PageId, TagEdit};
use zettel_db::approval::{Deed, Hidden, Label, Mark, Named, Place, Readers, Tagged};
use zettel_db::{Refusal, Scope};
use zettel_test_support::fixtures::{Tags, Tree};

use super::{name, new, rename, tagged};
use crate::approver::Always;
use crate::tree::support::{EDIT, Stage, refusal};

const fn people(people: u32, guests: u32) -> Readers {
    Readers {
        people,
        guests,
        is_public: false,
    }
}

fn titles(place: &Place) -> Vec<&str> {
    let titles = place.titles.iter();
    titles.map(|title| title.name.as_str()).collect()
}

fn asking(who: &Scope) -> (Scope, Arc<Always>) {
    let approver = Always::new(false);
    (who.clone().asking(approver.clone()), approver)
}

fn deed(approver: &Always) -> Result<Deed> {
    approver.asked().pop().context("nobody was asked")
}

fn plain<T>(name: T) -> Label<T> {
    Label { name, mark: None }
}

#[tokio::test]
async fn every_change_of_tags_says_what_it_does() -> Result<()> {
    let (stage, tags) = tagged().await?;
    let Stage { db, pages, .. } = &stage;
    let (admin, approver) = asking(&stage.admin);
    let not = Some(Refusal::NOT_APPROVED);
    let read_me = || anyhow::Ok(plain(name("Read me")?));

    assert_eq!(refusal(db.create_tag(&admin, &new("Soup")?).await), not);
    let expected = Deed::Name {
        of: Named::NewTag,
        seen_by: people(4, 0),
    };
    assert_eq!(deed(&approver)?, expected);

    // The guest reads a page with it.
    let seen_by = people(5, 1);
    let edited = db.edit_tag(&admin, tags.read_me, &rename("Begin")?).await;
    assert_eq!(refusal(edited), not);
    let tag = read_me()?;
    assert_eq!(deed(&approver)?, Deed::RenameTag { tag, seen_by });
    let color = BlockColor::Rose;
    let edit = TagEdit::SetColor { color };
    assert_eq!(refusal(db.edit_tag(&admin, tags.read_me, &edit).await), not);
    let tag = read_me()?;
    assert_eq!(deed(&approver)?, Deed::ColorTag { tag, seen_by });
    // And none with this one.
    let edited = db.edit_tag(&admin, tags.internal, &edit).await;
    assert_eq!(refusal(edited), not);
    let expected = Deed::ColorTag {
        tag: plain(name("internal")?),
        seen_by: people(4, 0),
    };
    assert_eq!(deed(&approver)?, expected);

    for (tag, text, (seen, trashed), hidden) in [
        (tags.read_me, "Read me", (2, 0), Hidden::Nothing),
        (tags.internal, "internal", (2, 1), Hidden::Nothing),
        (tags.personnel, "Personnel", (0, 0), Hidden::FromThePerson),
        (tags.unused, "Someday", (0, 0), Hidden::Nothing),
    ] {
        assert_eq!(refusal(db.delete_tag(&admin, tag).await), not);
        let expected = Deed::DeleteTag {
            tag: plain(name(text)?),
            pages: Tagged {
                seen,
                trashed,
                hidden,
            },
        };
        assert_eq!(deed(&approver)?, expected);
    }

    assert_eq!(
        refusal(db.tag_page(&admin, pages.root, tags.read_me).await),
        not
    );
    let Deed::TagPage { tag, to, readers } = deed(&approver)? else {
        bail!("{approver:?}");
    };
    assert_eq!(
        (tag, titles(&to), readers),
        (read_me()?, vec!["Plan"], people(4, 0))
    );
    let off = db.untag_page(&admin, pages.extended, tags.read_me).await;
    // An admin may only do what they may do with the page.
    assert_eq!(refusal(off), not);
    let Deed::UntagPage { tag, from, readers } = deed(&approver)? else {
        bail!("{approver:?}");
    };
    let place = vec!["Plan", "Notes for Gus"];
    assert_eq!(
        (tag, titles(&from), readers),
        (read_me()?, place, people(5, 1))
    );
    // Nothing has happened.
    let left = db.tags(&stage.admin).await?;
    assert_eq!(left.len(), 4);
    assert!(left.iter().any(|tag| tag.name.as_str() == "Read me"));
    let count = "SELECT count(*)::text FROM property_values";
    let count = stage.test_db.texts(count, &[]).await?;
    assert_eq!(count, [Some("5".to_owned())]);
    stage.close().await
}

/// Two tags may look the same to whoever approves. Whoever does not know of the other one is not told either.
#[tokio::test]
async fn a_tag_that_looks_like_another_one_is_told_apart() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage { db, pages, .. } = &stage;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let page: PageId = tree.page(pages.team.top(), "Shopping").await?;
    let list = tree.extend(page).await?;
    let guest = Grantee::User {
        user_id: stage.world.a.guest.id,
    };
    tree.grant(list, guest, EDIT).await?;
    let tags = Tags::new(&stage.test_db, &stage.world.a).await?;
    let blue = BlockColor::Blue;
    let first = tags.tag("Soup", blue, &[page]).await?;
    tags.tag("Bread", blue, &[]).await?;
    let second = tags.tag("sou\u{200b}p", blue, &[]).await?;

    let (admin, approver) = asking(&stage.admin);
    let mut made = Vec::new();
    for (tag, nth) in [(first, 1), (second, 2)] {
        assert!(db.delete_tag(&admin, tag).await.is_err());
        let Deed::DeleteTag { tag, .. } = deed(&approver)? else {
            bail!("{approver:?}");
        };
        let Some(Mark::Twin {
            nth: is,
            of,
            made: at,
        }) = tag.mark
        else {
            bail!("no mark: {tag:?}");
        };
        assert_eq!((is, of), (nth, 2));
        made.push(at);
    }
    let day = |at| serde_json::to_value(at).map(|at| at.to_string()[1..11].to_owned());
    let today = stage
        .test_db
        .texts("SELECT (now() AT TIME ZONE 'UTC')::date::text", &[]);
    assert_eq!(today.await?, [Some(day(made[0])?)], "when it was made");
    assert!(made[0] <= made[1]);

    let (guest, approver) = asking(&stage.guest);
    assert!(db.untag_page(&guest, page, first).await.is_err());
    let Deed::UntagPage { tag, .. } = deed(&approver)? else {
        bail!("{approver:?}");
    };
    assert_eq!(tag, plain(name("Soup")?));
    stage.close().await
}

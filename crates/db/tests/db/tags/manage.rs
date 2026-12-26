//! Making, changing and deleting tags.

use std::collections::BTreeSet;

use anyhow::Result;
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, BlockColor, Tag, TagEdit, TagId, TokenScope};
use zettel_db::{Constraint, DbError, WorkspaceSignal};
use zettel_test_support::fixtures::{PageWorld, TagWorld};

use super::{name, new, rename, tagged, touched};
use crate::support::{refused_as, scope, token_scope};
use crate::tenancy::{code, tenant_rows};
use crate::tree::support::{Stage, announced, same_list};

fn names(tags: &[Tag]) -> Vec<&str> {
    tags.iter().map(|tag| tag.name.as_str()).collect()
}

#[tokio::test]
async fn a_tag_is_made_changed_and_deleted() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db, member, admin, ..
    } = &stage;
    assert_eq!(db.tags(member).await?, []);
    let mut signals = db.signals();
    let soup = db.create_tag(member, &new("Soup")?).await?;
    assert_eq!(
        announced(&mut signals)?,
        [WorkspaceSignal::TagsChanged(Vec::new())]
    );
    db.create_tag(member, &new("bread")?).await?;
    announced(&mut signals)?;
    assert_eq!(names(&db.tags(member).await?), ["bread", "Soup"]);

    let edited = db.edit_tag(member, soup.id, &rename("Broth")?).await?;
    let renamed = Tag {
        name: name("Broth")?,
        ..soup.clone()
    };
    assert_eq!(edited, renamed);
    assert_eq!(
        announced(&mut signals)?,
        [WorkspaceSignal::TagsChanged(Vec::new())]
    );
    let color = BlockColor::Rose;
    let edit = TagEdit::SetColor { color };
    let edited = db.edit_tag(member, soup.id, &edit);
    assert_eq!(edited.await?, Tag { color, ..renamed });
    assert_eq!(
        announced(&mut signals)?,
        [WorkspaceSignal::TagsChanged(Vec::new())]
    );
    // It is called that already, so there is nothing to tell anybody.
    db.edit_tag(member, soup.id, &rename("Broth")?).await?;
    assert!(signals.try_recv().is_err());

    db.delete_tag(admin, soup.id).await?;
    assert_eq!(names(&db.tags(member).await?), ["bread"]);
    assert_eq!(
        announced(&mut signals)?,
        [WorkspaceSignal::TagsChanged(Vec::new())]
    );
    db.delete_tag(admin, soup.id).await?;
    assert!(signals.try_recv().is_err());
    let gone = db.edit_tag(member, soup.id, &rename("Soup")?).await;
    assert_eq!(refused_as(gone), Some(ApiErrorCode::NotFound));
    stage.close().await
}

#[tokio::test]
async fn names_are_compared_without_their_case() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, member) = (&stage.db, &stage.member);
    let soup = db.create_tag(member, &new("Übersicht")?).await?;
    let other = db.create_tag(member, &new("Soup")?).await?;
    let is_taken = |result: Result<Tag, DbError>| {
        matches!(
            result,
            Err(DbError::Constraint {
                constraint: Constraint::TagNameTaken,
                ..
            })
        )
    };
    assert!(is_taken(db.create_tag(member, &new("üBERSICHT")?).await));
    assert!(is_taken(
        db.edit_tag(member, other.id, &rename("übersicht")?).await
    ));
    // Its own name is not in the way.
    let louder = db.edit_tag(member, soup.id, &rename("ÜBERSICHT")?).await?;
    assert_eq!(louder.name, name("ÜBERSICHT")?);
    stage.close().await
}

/// Each of them would make the property that holds them.
#[tokio::test]
async fn ten_first_tags_at_once_make_one_property() -> Result<()> {
    let stage = Stage::new().await?;
    let mut making = JoinSet::new();
    for number in 0..10 {
        let (db, member) = (stage.db.clone(), stage.member.clone());
        let new = new(&format!("Tag {number}"))?;
        making.spawn(async move { db.create_tag(&member, &new).await });
    }
    while let Some(made) = making.join_next().await {
        made??;
    }
    assert_eq!(stage.db.tags(&stage.member).await?.len(), 10);
    let count = "SELECT count(*)::text FROM properties UNION ALL
                 SELECT count(DISTINCT position)::text FROM property_options";
    let count = stage.test_db.texts(count, &[]).await?;
    let expected = ["1", "10"].map(|it| Some(it.to_owned()));
    assert_eq!(count, expected, "properties, and places among the tags");
    stage.close().await
}

#[tokio::test]
async fn guests_make_no_tags_and_only_admins_delete_them() -> Result<()> {
    let (stage, tags) = tagged().await?;
    let (db, a) = (&stage.db, &stage.world.a);
    let token = async |scope| token_scope(&stage.test_db, db, a, &a.owner, scope).await;
    let reader = token(TokenScope::Read).await?;
    let sharer = token(TokenScope::Full).await?;
    let before = tenant_rows(&stage.test_db, a.id).await?;
    let forbidden = Some(ApiErrorCode::Forbidden);
    for (who, may_make) in [
        (&stage.guest, false),
        (&reader, false),
        (&stage.member, true),
        (&sharer, true),
    ] {
        let refused = db.delete_tag(who, tags.read_me).await;
        assert_eq!(refused_as(refused), forbidden, "{who:?} deletes");
        if !may_make {
            assert_eq!(
                refused_as(db.create_tag(who, &new("Mine")?).await),
                forbidden
            );
            let edited = db.edit_tag(who, tags.read_me, &rename("Mine")?).await;
            assert_eq!(refused_as(edited), forbidden, "{who:?} renames");
        }
    }
    assert_eq!(tenant_rows(&stage.test_db, a.id).await?, before);
    let made = db.create_tag(&sharer, &new("Mine")?).await?;
    let admin = token(TokenScope::Admin).await?;
    db.delete_tag(&admin, made.id).await?;
    stage.close().await
}

/// Search holds the ids of tags, so it does not care about their names.
#[tokio::test]
async fn a_deleted_tag_goes_off_every_page() -> Result<()> {
    let (stage, tags) = tagged().await?;
    let Stage {
        db, pages, admin, ..
    } = &stage;
    let mut known = BTreeSet::new();
    touched(&stage, &mut known).await?;
    let color = BlockColor::Violet;
    for edit in [rename("Other")?, TagEdit::SetColor { color }] {
        db.edit_tag(&stage.member, tags.internal, &edit).await?;
    }
    assert_eq!(touched(&stage, &mut known).await?, BTreeSet::new());

    // Whoever knows a tag only from its pages is told by who can read those.
    let mut signals = db.signals();
    db.edit_tag(&stage.member, tags.read_me, &rename("Begin")?)
        .await?;
    let mut lists = vec![pages.team.list, pages.extended_list];
    lists.sort_unstable();
    let mut told = announced(&mut signals)?;
    for signal in &mut told {
        if let WorkspaceSignal::TagsChanged(lists) = signal {
            lists.sort_unstable();
        }
    }
    assert_eq!(told, [WorkspaceSignal::TagsChanged(lists)]);
    db.delete_tag(admin, tags.internal).await?;
    let both = BTreeSet::from([pages.child, pages.trashed]);
    assert_eq!(touched(&stage, &mut known).await?, both);
    // Nobody shows the tags of a page in the trash.
    let told = same_list(pages.team.list, &[pages.child]);
    assert_eq!(
        announced(&mut signals)?,
        [told, WorkspaceSignal::TagsChanged(vec![pages.team.list])]
    );
    // The admin cannot see the page with this one.
    db.delete_tag(admin, tags.personnel).await?;
    let hidden = BTreeSet::from([pages.restricted]);
    assert_eq!(touched(&stage, &mut known).await?, hidden);
    let access = db.page_access(&stage.member, pages.restricted, crate::tree::support::VIEW);
    assert_eq!(db.tags_on_page(&access.await?).await?, []);
    stage.close().await
}

#[tokio::test]
async fn a_tag_of_another_workspace_is_unknown() -> Result<()> {
    let (stage, _) = tagged().await?;
    let (db, b) = (&stage.db, &stage.world.b);
    let elsewhere = PageWorld::create(&stage.test_db, b).await?;
    let foreign = TagWorld::create(&stage.test_db, b, &elsewhere).await?;
    let before = tenant_rows(&stage.test_db, b.id).await?;
    let both = scope(db, &stage.world.both, stage.world.a.id).await?;
    for tag in [foreign.read_me, TagId::generate()] {
        let edited = db.edit_tag(&both, tag, &rename("Mine")?).await;
        assert_eq!(refused_as(edited), Some(ApiErrorCode::NotFound));
        db.delete_tag(&both, tag).await?;
        let listed = db.tagged_pages(&both, tag, None).await;
        assert_eq!(code(listed), Some(ApiErrorCode::NotFound));
    }
    assert_eq!(tenant_rows(&stage.test_db, b.id).await?, before);
    let there = scope(db, &stage.world.both, b.id).await?;
    assert_eq!(db.tags(&there).await?.len(), 4);
    stage.close().await
}

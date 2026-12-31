//! Making, changing and deleting tags.

use std::collections::BTreeSet;

use anyhow::Result;
use tokio::task::JoinSet;
use zettel_api::{
    ApiErrorCode, BlockColor, PartOf, Tag, TagEdit, TagId, TokenActivityId, TokenScope,
};
use zettel_db::{Constraint, DbError, WorkspaceSignal};
use zettel_test_support::fixtures::{PageWorld, TagWorld};

use super::{name, new, read_all_again, rename, tagged, told_of_a_tag, touched};
use crate::support::{refused_as, scope, token_scope};
use crate::tenancy::{code, tenant_rows};
use crate::tree::support::{Stage, announced};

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
    let edit = TagEdit::Recolor { color };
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

/// Otherwise nobody could find out later which one it was.
#[tokio::test]
async fn what_is_written_down_about_a_program_names_the_tag_that_it_made() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a) = (&stage.db, &stage.world.a);
    let program = token_scope(&stage.test_db, db, a, &a.member, TokenScope::Write).await?;
    let program = db.begin_activity(program, TokenActivityId::generate(), "create_tag", None);
    let made = db.create_tag(&program.await?, &new("Soup")?).await?;
    let about = "SELECT subject_id::text FROM token_activity WHERE operation = 'create_tag'";
    let about = stage.test_db.texts(about, &[]).await?;
    assert_eq!(about, [Some(made.id.0.to_string())]);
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

/// Pages are found by what their tags are called, so search reads them again for a new name. For a new colour it does not.
#[tokio::test]
async fn search_reads_the_pages_again_for_a_new_name_alone() -> Result<()> {
    let (stage, tags) = tagged().await?;
    let Stage { db, pages, .. } = &stage;
    let mut known = BTreeSet::new();
    touched(&stage, &mut known).await?;
    let color = BlockColor::Violet;
    let same = rename("internal")?;
    for (edit, read_again) in [
        (rename("Other")?, vec![pages.child, pages.trashed]),
        (TagEdit::Recolor { color }, Vec::new()),
        (rename("Other")?, Vec::new()),
        (same, vec![pages.child, pages.trashed]),
    ] {
        db.edit_tag(&stage.member, tags.internal, &edit).await?;
        // Nobody waits for that.
        assert_eq!(touched(&stage, &mut known).await?, BTreeSet::new());
        read_all_again(&stage).await?;
        let touched = touched(&stage, &mut known).await?;
        assert_eq!(touched, read_again.into_iter().collect(), "{edit:?}");
    }

    // Whoever knows a tag only from its pages is told by who can read those.
    let mut signals = db.signals();
    db.edit_tag(&stage.member, tags.read_me, &rename("Begin")?)
        .await?;
    let mut lists = vec![pages.team.list, pages.extended_list];
    lists.sort_unstable();
    assert_eq!(told_of_a_tag(&mut signals)?, lists);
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
        let listed = db.tagged_pages(&both, tag, PartOf::default()).await;
        assert_eq!(code(listed), Some(ApiErrorCode::NotFound));
    }
    assert_eq!(tenant_rows(&stage.test_db, b.id).await?, before);
    let there = scope(db, &stage.world.both, b.id).await?;
    assert_eq!(db.tags(&there).await?.len(), 4);
    stage.close().await
}

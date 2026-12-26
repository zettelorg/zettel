//! Copies: what they are made of, and that nobody reads one who could not read the original.

use anyhow::{Context as _, Result};
use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, DuplicatedPage, Grantee, Icon, PageEdit, PageId, PageOrder,
    SubpageCopy,
};
use zettel_db::{PageSet, Readers, Scope, WorkspaceSignal};
use zettel_test_support::fixtures::Tree;

use super::support::{EDIT, FULL, Stage, VIEW, announced, below};
use crate::support::{refused_as, run};

/// Every page with a title, whoever can see it.
async fn with_title(stage: &Stage, title: &str) -> Result<Vec<PageId>> {
    let pages: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM pages WHERE title = $1 ORDER BY id")
        .bind(title)
        .fetch_all(stage.test_db.pool())
        .await?;
    Ok(pages.into_iter().map(PageId).collect())
}

/// Who of everybody in the workspace can read `page`.
async fn readers(stage: &Stage, page: PageId) -> [bool; 4] {
    let mut readers = [false; 4];
    let people = [&stage.owner, &stage.admin, &stage.member, &stage.guest];
    for (reads, person) in readers.iter_mut().zip(people) {
        *reads = stage.read(person, page).await.is_some();
    }
    readers
}

/// Each copy below `copy`, with the page of the same title below `source`.
async fn assert_no_new_readers(stage: &Stage, copy: PageId, source: PageId) -> Result<usize> {
    let pairs: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "WITH RECURSIVE sub AS (
           SELECT $1::uuid AS copy, $2::uuid AS source
           UNION ALL
           SELECT c.id, o.id FROM sub
             JOIN pages c ON c.parent_id = sub.copy
             JOIN pages o ON o.parent_id = sub.source AND o.title = c.title
         ) SELECT copy, source FROM sub",
    )
    .bind(copy.0)
    .bind(source.0)
    .fetch_all(stage.test_db.pool())
    .await?;
    for (copy, source) in &pairs {
        let copy = readers(stage, PageId(*copy)).await;
        let source = readers(stage, PageId(*source)).await;
        let is_new = copy
            .iter()
            .zip(source)
            .any(|(copy, source)| *copy && !source);
        assert!(!is_new, "the original: {source:?}, the copy: {copy:?}");
    }
    Ok(pairs.len())
}

#[tokio::test]
async fn a_copy_stands_next_to_the_original_and_starts_anew() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let mut signals = db.signals();
    let copied = db.duplicate_page(&stage.member, pages.root, SubpageCopy::None);
    let DuplicatedPage {
        page,
        skipped_restricted,
    } = copied.await?;
    assert_eq!(
        (page.node.title.as_str(), skipped_restricted),
        ("Plan (copy)", 0)
    );
    let creator = page.created_by.map(|person| person.user_id);
    assert_eq!(creator, Some(stage.member.user_id()));
    assert_eq!(page.node.updated_at, page.created_at);
    let titles = ["Plan", "Plan (copy)", "Old plan", "Left behind"];
    assert_eq!(stage.titles(pages.team.top()).await?, titles);
    assert_eq!(stage.titles(below(page.node.id)).await?, [""; 0]);
    let appeared = PageSet::Appeared {
        after: pages.team.list,
        page_ids: vec![page.node.id],
    };
    assert_eq!(announced(&mut signals)?, [WorkspaceSignal::Pages(appeared)]);
    assert_eq!(
        readers(&stage, page.node.id).await,
        [true, true, true, false]
    );
    stage.close().await
}

/// `Plan` holds `Budget`, with the member's `Salaries` below it, and `Notes for Gus`, which adds the
/// guest. There is one more restricted page below `Salaries`, and one that is in the trash.
#[tokio::test]
async fn subpages_come_along_but_for_restricted_ones() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db,
        pages,
        member,
        owner,
        ..
    } = &stage;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let deeper = tree.page(below(pages.restricted), "Bonuses").await?;
    let list = tree.restrict(deeper).await?;
    let user_id = member.user_id();
    tree.grant(list, Grantee::User { user_id }, VIEW).await?;
    // It has the list of the restricted page, and goes with it.
    let salaries = below(pages.restricted);
    stage
        .create(member, salaries, PageOrder::Last, "Inner")
        .await?;
    let notes = below(pages.extended);
    stage.create(member, notes, PageOrder::Last, "Deep").await?;
    let old = stage.create(member, below(pages.child), PageOrder::Last, "Old");
    db.trash_page(member, old.await?.node.id).await?;

    let mut signals = db.signals();
    let by_member = db
        .duplicate_page(member, pages.root, SubpageCopy::All)
        .await?;
    let copy = by_member.page.node.id;
    // Both are left out, and the member can see both.
    assert_eq!(by_member.skipped_restricted, 2);
    let told = announced(&mut signals)?;
    let [WorkspaceSignal::Pages(PageSet::Appeared { after, page_ids })] = told.as_slice() else {
        panic!("{told:?}");
    };
    assert_eq!((*after, page_ids.len()), (pages.team.list, 4));
    assert_eq!(assert_no_new_readers(&stage, copy, pages.root).await?, 4);
    assert_eq!(
        stage.titles(below(copy)).await?,
        ["Budget", "Notes for Gus"]
    );
    for (title, copies) in [
        ("Budget", 2),
        ("Deep", 2),
        ("Salaries", 1),
        ("Bonuses", 1),
        ("Inner", 1),
        ("Old", 1),
    ] {
        assert_eq!(with_title(&stage, title).await?.len(), copies, "{title}");
    }
    // The guest was added to the original. Nobody added them to the copy.
    let notes = with_title(&stage, "Notes for Gus").await?;
    let notes = notes.into_iter().find(|page| *page != pages.extended);
    let notes = notes.context("it is copied")?;
    assert_eq!(readers(&stage, notes).await, [true, true, true, false]);

    // The owner sees neither, and is not told that there is anything.
    let by_owner = db
        .duplicate_page(owner, pages.root, SubpageCopy::All)
        .await?;
    assert_eq!(by_owner.skipped_restricted, 0);
    stage.close().await
}

/// `Salaries` is below `Budget`, which everybody can edit.
#[tokio::test]
async fn the_copy_of_a_restricted_page_is_for_the_caller_alone() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, member) = (&stage.db, &stage.pages, &stage.member);
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let salaries = below(pages.restricted);
    stage
        .create(member, salaries, PageOrder::Last, "Below")
        .await?;
    let user_id = stage.admin.user_id();
    let admin = Grantee::User { user_id };
    tree.grant(pages.restricted_list, admin, VIEW).await?;
    let mut signals = db.signals();
    // Reading is enough to copy, and the copy is theirs altogether.
    let copied = db.duplicate_page(&stage.admin, pages.restricted, SubpageCopy::All);
    let copied = copied.await?.page.node;
    assert_eq!(copied.level, FULL);
    let mine = with_title(&stage, "Below").await?;
    let mine = *mine.last().context("it is copied")?;
    for copy in [copied.id, mine] {
        assert_eq!(readers(&stage, copy).await, [false, true, false, false]);
    }
    let told = announced(&mut signals)?;
    let [
        WorkspaceSignal::AccessChanged(readers),
        WorkspaceSignal::Pages(PageSet::Appeared { after, page_ids }),
    ] = told.as_slice()
    else {
        panic!("{told:?}");
    };
    assert_eq!(*readers, Readers::People(vec![user_id]));
    // No reader of `Budget` hears that there is a new page.
    assert!(![pages.team.list, pages.restricted_list].contains(after));
    assert_eq!(page_ids.len(), 2);
    let count = assert_no_new_readers(&stage, copied.id, pages.restricted).await?;
    assert_eq!(count, 2);
    stage.close().await
}

/// The guest may edit `Notes for Gus` here, and a restricted page below it.
#[tokio::test]
async fn a_guest_does_not_copy_a_restricted_page() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, guest) = (&stage.db, &stage.pages, &stage.guest);
    let raise = "UPDATE access_grants SET level = 30 WHERE user_id = $1";
    run(stage.test_db.pool(), raise, &stage.world.a.guest).await?;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let secret = tree.page(below(pages.extended), "Secret").await?;
    let list = tree.restrict(secret).await?;
    let user_id = guest.user_id();
    tree.grant(list, Grantee::User { user_id }, EDIT).await?;
    for subpages in [SubpageCopy::None, SubpageCopy::All] {
        let copied = db.duplicate_page(guest, secret, subpages).await;
        assert_eq!(refused_as(copied), Some(ApiErrorCode::Forbidden));
    }
    // A page like any other is fine.
    let open = stage.create(guest, below(pages.extended), PageOrder::Last, "Open");
    let open = open.await?.node.id;
    db.duplicate_page(guest, open, SubpageCopy::All).await?;
    // They may edit this one, and not see what it is in: that they are told.
    let copied = db
        .duplicate_page(guest, pages.extended, SubpageCopy::None)
        .await;
    assert_eq!(refused_as(copied), Some(ApiErrorCode::Forbidden));
    stage.close().await
}

#[tokio::test]
async fn it_takes_a_page_to_read_and_a_place_to_edit() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let library = tree.team_space("Library").await?;
    let comment = AccessLevel::Comment;
    tree.grant(library.list, Grantee::Everyone, comment).await?;
    let book = tree.page(library.top(), "Book").await?;
    for (who, page, code) in [
        (&stage.member, book, ApiErrorCode::Forbidden),
        (&stage.owner, pages.restricted, ApiErrorCode::NotFound),
        (&stage.owner, PageId::generate(), ApiErrorCode::NotFound),
        (&stage.member, pages.trashed, ApiErrorCode::PageTrashed),
        // They may edit it, and not the space.
        (&stage.member, pages.shared, ApiErrorCode::Forbidden),
    ] {
        let copied = db.duplicate_page(who, page, SubpageCopy::All).await;
        assert_eq!(refused_as(copied), Some(code), "{page:?}");
    }
    stage.close().await
}

/// `count` pages below `parent`, as its owner could make them.
async fn many_below(stage: &Stage, parent: PageId, count: i32) -> Result<()> {
    sqlx::query(
        "INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title)
         SELECT workspace_id, uuidv7(), space_id, id, 'd' || lpad(i::text, 6, '0'), access_list_id, 'Many'
           FROM pages, generate_series(1, $2) i WHERE id = $1",
    )
    .bind(parent.0)
    .bind(count)
    .execute(stage.test_db.pool())
    .await?;
    Ok(())
}

#[tokio::test]
async fn a_thousand_pages_are_copied_and_no_more() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, member) = (&stage.db, &stage.member);
    let page = stage.create(member, stage.pages.private.top(), PageOrder::Last, "Big");
    let page = page.await?.node.id;
    many_below(&stage, page, 999).await?;
    let copied = db.duplicate_page(member, page, SubpageCopy::All).await?;
    let copies = stage.titles(below(copied.page.node.id)).await?;
    assert_eq!(copies.len(), 999);
    let one_more = stage.create(member, below(page), PageOrder::Last, "Last");
    one_more.await?;
    let copied = db.duplicate_page(member, page, SubpageCopy::All).await;
    assert_eq!(refused_as(copied), Some(ApiErrorCode::Conflict));
    // Alone it is one page.
    db.duplicate_page(member, page, SubpageCopy::None).await?;
    stage.close().await
}

/// What a program reads that is confined to a space goes nowhere where others read it.
#[tokio::test]
async fn a_program_for_one_space_copies_what_it_sees() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let program: Scope = stage.program_for(pages.team.id).await?;
    let copied = db
        .duplicate_page(&program, pages.root, SubpageCopy::All)
        .await?;
    // The member behind it could see the restricted page, and it cannot.
    assert_eq!(copied.skipped_restricted, 0);
    assert_no_new_readers(&stage, copied.page.node.id, pages.root).await?;
    for page in [pages.restricted, pages.diary] {
        let copied = db.duplicate_page(&program, page, SubpageCopy::None).await;
        assert_eq!(refused_as(copied), Some(ApiErrorCode::NotFound));
    }
    stage.close().await
}

/// The owner made `Budget` and gave it an icon, and the member copies it with `Plan`.
#[tokio::test]
async fn a_copied_subpage_has_its_icon_and_belongs_to_whoever_copied_it() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, member) = (&stage.db, &stage.pages, &stage.member);
    let icon = Icon::try_from("\u{1f41f}".to_owned())?;
    let edit = PageEdit::SetIcon { icon: icon.clone() };
    db.edit_page(&stage.owner, pages.child, &edit).await?;
    db.duplicate_page(member, pages.root, SubpageCopy::All)
        .await?;
    let copies = with_title(&stage, "Budget").await?;
    let copy = copies.into_iter().find(|page| *page != pages.child);
    let copy = stage.read(member, copy.context("it is copied")?).await;
    let copy = copy.context("the member reads it")?;
    assert_eq!(copy.node.icon, Some(icon));
    let creator = copy.created_by.map(|person| person.user_id);
    assert_eq!(creator, Some(member.user_id()));
    assert_eq!(copy.node.updated_at, copy.created_at);
    stage.close().await
}

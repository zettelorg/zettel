//! Into the trash and out of it.

use anyhow::{Context as _, Result};
use uuid::Uuid;
use zettel_api::{
    AccessChangeConsent, AccessListId, ApiErrorCode, Grantee, NewPlace, PageId, PageKind, PageMove,
    PageRestore, PageState, ParentRef, PartOf, Placement, RestorePlace, SeveralPages, TrashedPage,
};
use zettel_db::{PageSet, Scope, WorkspaceSignal};
use zettel_test_support::fixtures::Tree;

use super::support::{EDIT, FULL, Stage, access_moved, announced, below, changed, gone, refusal};
use crate::support::refused_as;

const ASK: AccessChangeConsent = AccessChangeConsent::Ask;
const ACCEPT: AccessChangeConsent = AccessChangeConsent::Accept;
const ORIGINAL: PageRestore = PageRestore::Original;

fn into(parent: ParentRef, access_change: AccessChangeConsent) -> PageRestore {
    PageRestore::Into(PageMove {
        place: NewPlace::last_in(parent),
        access_change,
    })
}

fn back(after: AccessListId, page_ids: &[PageId]) -> WorkspaceSignal {
    let page_ids = page_ids.to_vec();
    WorkspaceSignal::Pages(PageSet::Appeared { after, page_ids })
}

/// The line of the trash for `page`, as `reader` sees it.
async fn line(stage: &Stage, reader: &Scope, page: PageId) -> Result<Option<TrashedPage>> {
    let trash = stage.db.trash(reader, PartOf::default()).await?.items;
    Ok(trash.into_iter().find(|line| line.id == page))
}

async fn is_live(stage: &Stage, page: PageId) -> Result<bool> {
    let live = sqlx::query_scalar("SELECT trashed_at IS NULL FROM pages WHERE id = $1");
    Ok(live.bind(page.0).fetch_one(stage.test_db.pool()).await?)
}

/// A database without an icon of its own is drawn with the sign of one, also in the trash.
#[tokio::test]
async fn the_trash_says_which_pages_are_databases() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    stage
        .db
        .turn_into_database(&stage.owner, pages.child)
        .await?;
    for (page, kind) in [
        (pages.child, PageKind::Database),
        (pages.root, PageKind::Page),
    ] {
        stage.db.trash_page(&stage.owner, page).await?;
        let shown = line(&stage, &stage.owner, page).await?;
        assert_eq!(shown.context("it is in the trash")?.kind, kind);
    }
    stage.close().await
}

#[tokio::test]
async fn everything_below_goes_along_and_its_readers_are_told() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let mut signals = db.signals();
    db.trash_page(&stage.member, pages.root).await?;
    let told = announced(&mut signals)?;
    let expected = [
        gone(pages.team.list, &[pages.root, pages.child]),
        gone(pages.restricted_list, &[pages.restricted]),
        gone(pages.extended_list, &[pages.extended]),
    ];
    assert_eq!(told.len(), expected.len(), "{told:?}");
    for signal in expected {
        assert!(told.contains(&signal), "{signal:?}: {told:?}");
    }
    let shown = line(&stage, &stage.member, pages.root).await?;
    let shown = shown.context("it is in the trash")?;
    assert_eq!((shown.level, shown.restore), (EDIT, RestorePlace::Original));
    let by = shown.by.context("the account is there")?;
    assert_eq!(by.user_id, stage.member.user_id());
    assert_eq!(by.display_name.as_str(), "member-a");
    // It went along with one that they see.
    assert_eq!(line(&stage, &stage.member, pages.child).await?, None);
    let again = db.trash_page(&stage.member, pages.child).await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::PageTrashed));
    stage.close().await
}

fn together(page_ids: &[PageId]) -> Result<SeveralPages> {
    Ok(SeveralPages::try_from(page_ids.to_vec())?)
}

/// One below another one goes along with it, and comes back with it. One that is named twice is one.
#[tokio::test]
async fn several_go_together_and_those_below_them_go_along() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, member) = (&stage.db, &stage.pages, &stage.member);
    let mut signals = db.signals();
    let several = together(&[pages.child, pages.diary, pages.root, pages.diary])?;
    let trashed = db.trash_pages(member, &several).await?;
    assert_eq!(trashed.went_along, [pages.child]);
    // The others stand in the answer as the list of the trash has them, in the order in which they were named.
    let mut lines = Vec::new();
    for page in [pages.diary, pages.root] {
        lines.push(
            line(&stage, member, page)
                .await?
                .context("it is not there")?,
        );
    }
    assert_eq!(trashed.pages, lines);
    // Every reader hears of it once.
    let told = announced(&mut signals)?;
    let root = gone(pages.team.list, &[pages.root, pages.child]);
    assert!(told.contains(&root), "{told:?}");
    assert_eq!(told.len(), 4, "{told:?}");
    for (page, is_listed) in [
        (pages.root, true),
        (pages.diary, true),
        (pages.child, false),
    ] {
        assert!(!is_live(&stage, page).await?);
        assert_eq!(line(&stage, member, page).await?.is_some(), is_listed);
    }
    db.restore_page(member, pages.root, &ORIGINAL).await?;
    assert!(is_live(&stage, pages.child).await?);
    assert!(!is_live(&stage, pages.diary).await?);
    stage.close().await
}

/// A program that may only go into one space cannot take away what it does not see. The person can.
#[tokio::test]
async fn a_confined_program_trashes_only_what_it_sees() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let program = stage.program_for(pages.team.id).await?;
    for page in [pages.child, pages.root] {
        let trashed = db.trash_page(&program, page).await;
        let refusal = refusal(trashed).context("it was trashed")?;
        assert_eq!(refusal.code, ApiErrorCode::Forbidden);
    }
    let leaf = stage
        .create(&program, NewPlace::last_in(below(pages.child)), "Leaf")
        .await?;
    let together = together(&[leaf.id, pages.child])?;
    let refusal =
        refusal(db.trash_pages(&program, &together).await).context("they were trashed")?;
    assert_eq!(refusal.code, ApiErrorCode::Forbidden);
    db.trash_page(&program, leaf.id).await?;
    let trashed = db.trash_page(&stage.member, pages.child).await?;
    // The answer is what there is to say about the page from then on.
    assert_eq!(trashed.id, pages.child);
    assert!(matches!(trashed.state, PageState::Trashed { .. }));
    assert_eq!(Some(trashed), stage.read(&stage.member, pages.child).await);
    stage.close().await
}

#[tokio::test]
async fn several_go_only_if_each_of_them_may() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let unknown = PageId::generate();
    let several = |other| together(&[pages.child, other]);
    let refused = db.trash_pages(&stage.member, &several(unknown)?).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::NotFound));
    // Nobody learns that a page is there which they cannot open.
    let ask = |page| together(&[page]);
    let hidden = refusal(db.trash_pages(&stage.guest, &ask(pages.root)?).await);
    let missing = refusal(db.trash_pages(&stage.guest, &ask(unknown)?).await);
    assert!(hidden.is_some());
    assert_eq!(hidden, missing);
    assert!(is_live(&stage, pages.child).await?);
    // The guest reads the one, and may not change it.
    let refused = db
        .trash_pages(&stage.guest, &together(&[pages.extended])?)
        .await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));

    db.trash_page(&stage.member, pages.diary).await?;
    let refused = db.trash_pages(&stage.member, &several(pages.diary)?).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::PageTrashed));
    assert!(is_live(&stage, pages.child).await?);
    stage.close().await
}

#[tokio::test]
async fn whoever_may_not_edit_a_page_does_not_trash_or_restore_it() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, guest) = (&stage.db, &stage.pages, &stage.guest);
    let trashed = db.trash_page(guest, pages.extended).await;
    assert_eq!(refused_as(trashed), Some(ApiErrorCode::Forbidden));
    let unknown = refusal(db.trash_page(guest, PageId::generate()).await);
    assert_eq!(refusal(db.trash_page(guest, pages.root).await), unknown);

    db.trash_page(&stage.member, pages.root).await?;
    // Its parent is hidden from the guest, so it is in their list.
    let shown = line(&stage, guest, pages.extended).await?;
    let shown = shown.context("they can read it")?;
    assert_eq!(shown.restore, RestorePlace::NotAllowed);
    for to in [ORIGINAL, into(below(pages.extended), ACCEPT)] {
        let restored = db.restore_page(guest, pages.extended, &to).await;
        assert_eq!(refused_as(restored), Some(ApiErrorCode::Forbidden));
        let restored = refusal(db.restore_page(guest, pages.root, &to).await);
        assert_eq!(restored, unknown);
    }
    let live = db.restore_page(&stage.member, pages.diary, &ORIGINAL).await;
    assert_eq!(refused_as(live), Some(ApiErrorCode::Conflict));
    stage.close().await
}

/// Two were put in the trash one after the other, the second above the first.
#[tokio::test]
async fn restoring_brings_back_what_went_together_and_nothing_else() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, member) = (&stage.db, &stage.pages, &stage.member);
    db.trash_page(member, pages.child).await?;
    db.trash_page(member, pages.root).await?;
    // Not to where it was, as long as that is in the trash.
    let shown = line(&stage, member, pages.child).await?;
    let shown = shown.context("somebody put it there")?;
    assert_eq!(shown.restore, RestorePlace::Choose);
    let refused = db.restore_page(member, pages.child, &ORIGINAL).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::ParentTrashed));

    let mut signals = db.signals();
    let root = db.restore_page(member, pages.root, &ORIGINAL).await?;
    assert_eq!(root.state, PageState::Live);
    let told = announced(&mut signals)?;
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(told.contains(&back(pages.team.list, &[pages.root])));
    assert!(told.contains(&back(pages.extended_list, &[pages.extended])));
    for (page, live) in [
        (pages.root, true),
        (pages.extended, true),
        (pages.child, false),
        (pages.restricted, false),
    ] {
        assert_eq!(is_live(&stage, page).await?, live, "{page:?}");
    }
    let shown = line(&stage, member, pages.child).await?;
    let shown = shown.context("it stays")?;
    assert_eq!(shown.restore, RestorePlace::Original);
    db.restore_page(member, pages.child, &ORIGINAL).await?;
    assert!(is_live(&stage, pages.restricted).await?);
    assert_eq!(
        stage.titles(below(pages.root)).await?,
        ["Budget", "Notes for Gus"]
    );
    let trash = "SELECT id FROM pages WHERE trash_root_id IS NOT NULL OR trashed_by IS NOT NULL";
    let left: Vec<Uuid> = sqlx::query_scalar(trash)
        .fetch_all(stage.test_db.pool())
        .await?;
    assert_eq!(left.len(), 2, "`Old plan` and `Old budget`");
    stage.close().await
}

/// Only a part of what went to the trash together.
#[tokio::test]
async fn a_page_is_restored_to_another_place_by_itself() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, member) = (&stage.db, &stage.pages, &stage.member);
    let page = pages.trashed_child;
    let refused = db.restore_page(member, page, &ORIGINAL).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::ParentTrashed));
    let back_below = into(below(pages.trashed), ASK);
    let refused = db.restore_page(member, page, &back_below).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::PageTrashed));
    let below_itself = db.restore_page(member, page, &into(below(page), ASK)).await;
    assert_eq!(refused_as(below_itself), Some(ApiErrorCode::Conflict));
    assert!(!is_live(&stage, page).await?);

    let mut signals = db.signals();
    let to = into(below(pages.root), ASK);
    let restored = db.restore_page(member, page, &to).await?;
    let parent_id = pages.root;
    assert_eq!(restored.placement(), Placement::Child { parent_id });
    assert_eq!(restored.state, PageState::Live);
    let team = pages.team.list;
    let told = [back(team, &[page]), changed(team, team, &[page])];
    assert_eq!(announced(&mut signals)?, told);
    let titles = ["Budget", "Notes for Gus", "Old budget"];
    assert_eq!(stage.titles(below(pages.root)).await?, titles);
    assert!(!is_live(&stage, pages.trashed).await?);
    stage.close().await
}

/// Without this, whoever may edit a page of the team could take it for themselves.
#[tokio::test]
async fn the_trash_is_no_way_around_the_rules_of_a_move() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db,
        pages,
        member,
        owner,
        ..
    } = &stage;
    db.trash_page(member, pages.child).await?;
    for consent in [ASK, ACCEPT] {
        let to = into(pages.private.top(), consent);
        let taken = db.restore_page(member, pages.child, &to).await;
        assert_eq!(refused_as(taken), Some(ApiErrorCode::Forbidden));
        assert!(!is_live(&stage, pages.child).await?);
    }
    let to = pages.empty.top();
    let asked = db.restore_page(owner, pages.child, &into(to, ASK)).await;
    assert_eq!(refused_as(asked), Some(ApiErrorCode::AccessWouldChange));
    assert!(!is_live(&stage, pages.child).await?);
    let mut signals = db.signals();
    let restored = db
        .restore_page(owner, pages.child, &into(to, ACCEPT))
        .await?;
    assert_eq!(restored.in_space_id, Some(pages.empty.id));
    let told = announced(&mut signals)?;
    assert!(
        told.contains(&access_moved(pages.team.list, pages.empty.list)),
        "{told:?}"
    );
    assert_eq!(stage.read(member, pages.child).await, None);
    // The page below that is the member's own went along.
    let restricted = stage.read(member, pages.restricted).await;
    let restricted = restricted.context("it is still theirs")?;
    assert_eq!(restricted.state, PageState::Live);
    assert_eq!(restricted.placement(), Placement::Detached);
    stage.close().await
}

/// The same rows as for a move: what the page takes from above, where it goes, and who asks.
#[tokio::test]
async fn restoring_elsewhere_asks_what_a_move_asks() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db,
        pages,
        member,
        owner,
        ..
    } = &stage;
    let forbidden = Some(ApiErrorCode::Forbidden);
    let would_change = Some(ApiErrorCode::AccessWouldChange);
    let (private, empty) = (pages.private.top(), pages.empty.top());
    let (team, child) = (pages.team.top(), below(pages.child));
    for (page, who, to, consent, expected) in [
        (pages.extended, member, private, ASK, forbidden),
        (pages.extended, member, private, ACCEPT, forbidden),
        (pages.extended, owner, empty, ASK, would_change),
        (pages.extended, member, team, ASK, None),
        (pages.extended, member, child, ASK, None),
        (pages.extended, owner, empty, ACCEPT, None),
        (pages.trashed, member, private, ACCEPT, forbidden),
        (pages.trashed, owner, empty, ASK, would_change),
        (pages.trashed, member, child, ASK, None),
        (pages.trashed, owner, empty, ACCEPT, None),
        (pages.restricted, member, private, ASK, None),
        (pages.restricted, member, child, ASK, None),
        (
            pages.trashed,
            owner,
            pages.closed.top(),
            ACCEPT,
            Some(ApiErrorCode::NotFound),
        ),
        (
            pages.trashed,
            owner,
            below(pages.extended),
            ASK,
            would_change,
        ),
    ] {
        if is_live(&stage, page).await? {
            let by = if page == pages.restricted {
                member
            } else {
                owner
            };
            db.trash_page(by, page).await?;
        }
        let restored = db.restore_page(who, page, &into(to, consent)).await;
        let what = format!("{page:?} to {to:?}, {consent:?}");
        assert_eq!(restored.is_ok(), expected.is_none(), "{what}");
        assert_eq!(refused_as(restored), expected, "{what}");
        assert_eq!(is_live(&stage, page).await?, expected.is_none(), "{what}");
    }
    stage.close().await
}

/// `Minutes` is in a space that the member cannot open.
#[tokio::test]
async fn a_page_goes_back_to_a_place_that_the_caller_cannot_see() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    db.trash_page(&stage.member, pages.shared).await?;
    let restored = db
        .restore_page(&stage.member, pages.shared, &ORIGINAL)
        .await?;
    assert_eq!(
        (restored.in_space_id, restored.state),
        (None, PageState::Live)
    );
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let below_minutes = tree.page(below(pages.shared), "Draft").await?;
    let list = tree.restrict(below_minutes).await?;
    let admin = Grantee::User {
        user_id: stage.admin.user_id(),
    };
    tree.grant(list, admin, EDIT).await?;
    let cut = "DELETE FROM access_grants WHERE access_list_id = $1 AND user_id = $2";
    let cut = sqlx::query(cut).bind(pages.closed.list.0);
    let cut = cut.bind(stage.admin.user_id().0);
    cut.execute(stage.test_db.pool()).await?;
    // Now neither the page above nor the space is the admin's to see.
    db.trash_page(&stage.admin, below_minutes).await?;
    let restored = db
        .restore_page(&stage.admin, below_minutes, &ORIGINAL)
        .await?;
    assert_eq!(restored.placement(), Placement::Detached);
    stage.close().await
}

/// The owner puts `Plan` in the trash, and knows nothing of `Salaries` below it.
#[tokio::test]
async fn a_hidden_page_goes_along_and_its_reader_gets_it_back() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, member) = (&stage.db, &stage.pages, &stage.member);
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    // Somebody who sees nothing but that page.
    let guest = Grantee::User {
        user_id: stage.guest.user_id(),
    };
    tree.grant(pages.restricted_list, guest, EDIT).await?;
    db.trash_page(&stage.owner, pages.root).await?;
    assert_eq!(line(&stage, &stage.owner, pages.restricted).await?, None);
    let shown = line(&stage, &stage.guest, pages.restricted).await?;
    let shown = shown.context("its reader sees that it is in the trash")?;
    assert_eq!((shown.level, shown.restore), (EDIT, RestorePlace::Choose));
    let refused = db
        .restore_page(&stage.guest, pages.restricted, &ORIGINAL)
        .await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::ParentTrashed));
    let to = into(pages.private.top(), ASK);
    let restored = db.restore_page(member, pages.restricted, &to).await?;
    assert_eq!(restored.level, FULL);
    assert!(!is_live(&stage, pages.child).await?);
    // What went to the trash with it does not take it back there.
    db.restore_page(member, pages.root, &ORIGINAL).await?;
    let page = stage.read(member, pages.restricted).await;
    let page = page.context("it is theirs")?;
    assert_eq!(page.in_space_id, Some(pages.private.id));
    stage.close().await
}

#[tokio::test]
async fn a_program_for_one_space_restores_nothing_out_of_it() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let program = stage.program_for(pages.team.id).await?;
    let taken = into(pages.private.top(), ACCEPT);
    let taken = db.restore_page(&program, pages.trashed, &taken).await;
    assert_eq!(refused_as(taken), Some(ApiErrorCode::NotFound));
    db.trash_page(&stage.member, pages.diary).await?;
    let elsewhere = db.restore_page(&program, pages.diary, &ORIGINAL).await;
    assert_eq!(refused_as(elsewhere), Some(ApiErrorCode::NotFound));
    let trash = db.trash(&program, PartOf::default()).await?.items;
    assert_eq!(
        trash.iter().map(|page| page.id).collect::<Vec<_>>(),
        [pages.trashed]
    );
    db.restore_page(&program, pages.trashed, &ORIGINAL).await?;
    stage.close().await
}

/// Two people put things there at the same moment, and it goes on in the middle of that.
#[tokio::test]
async fn a_long_trash_comes_in_parts_without_gaps() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner) = (&stage.db, &stage.pages, &stage.owner);
    let many = "INSERT INTO pages (workspace_id, id, space_id, position, access_list_id, trashed_at,
                                   trash_root_id)
                SELECT l.workspace_id, new.id, l.space_id, 'd' || lpad(i::text, 6, '0') || '1', l.id,
                       now() - make_interval(mins => i % 3), new.id
                  FROM access_lists l, generate_series(1, 1001) i, LATERAL (SELECT uuidv7() AS id WHERE i > 0) new
                 WHERE l.id = $1";
    let many = sqlx::query(many).bind(pages.empty.list.0);
    many.execute(stage.test_db.pool()).await?;

    let first = db.trash(owner, PartOf::default()).await?;
    let place = first.next.context("there is more")?;
    let last = first.items.last().context("it has pages")?;
    assert_eq!((place.at(), place.page_id()), (last.at, last.id));
    // It goes on there, also when that page is gone by then.
    db.delete_page(owner, last.id).await?;
    let second = db.trash(owner, PartOf::behind(first.next)).await?;
    let third = db.trash(owner, PartOf::behind(second.next)).await?;
    assert_eq!((first.items.len(), second.items.len()), (500, 500));
    // `Old plan` is there as well.
    assert_eq!((third.items.len(), third.next), (2, None));
    let all = [first.items, second.items, third.items].concat();
    let order = |page: &TrashedPage| (std::cmp::Reverse(page.at), page.id);
    assert!(all.is_sorted_by(|a, b| order(a) < order(b)));

    // Exactly one part.
    let rest = "DELETE FROM pages WHERE id = ANY($1)";
    let rest = sqlx::query(rest).bind(all[500..].iter().map(|page| page.id.0).collect::<Vec<_>>());
    rest.execute(stage.test_db.pool()).await?;
    let only = "INSERT INTO pages (workspace_id, id, space_id, position, access_list_id, trashed_at, trash_root_id)
                SELECT l.workspace_id, $2, l.space_id, 'zz', l.id, now(), $2 FROM access_lists l WHERE l.id = $1";
    let only = sqlx::query(only)
        .bind(pages.empty.list.0)
        .bind(PageId::generate().0);
    only.execute(stage.test_db.pool()).await?;
    let only = db.trash(owner, PartOf::default()).await?;
    assert_eq!((only.items.len(), only.next), (500, None));
    stage.close().await
}

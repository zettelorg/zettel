//! Starting an import: where it goes, what it may, and which notes are there already.

use anyhow::{Context as _, Result, bail};
use zettel_api::{
    ApiErrorCode, ImportId, ImportItemFilter, ImportRoom, ImportStatus, PageId, ParentRef, PartOf,
    PublicConsent, PublicReach, SpaceId, StartImport, UnlinkedChoice,
};
use zettel_db::imports::NewItem;
use zettel_test_support::fixtures::{Actor, PublicLinks};

use super::support::{Stage, into, note, read_note, with_files};
use crate::tenancy::code;

fn three() -> [NewItem; 3] {
    [
        note(0, "a", None),
        note(1, "b", Some(0)),
        note(2, "c", None),
    ]
}

async fn existing(stage: &Stage, who: &Actor, import: ImportId) -> Result<Vec<u32>> {
    let scope = stage.scope(who).await?;
    let only = (Some(ImportItemFilter::Existing), None);
    let items = stage
        .db
        .import_items(&scope, import, only, PartOf::default())
        .await?;
    Ok(items.items.iter().map(|item| item.ordinal.0).collect())
}

/// What the report says of them, as `viewer` sees it, and what the other notes need.
async fn told(stage: &Stage, viewer: &Actor, import: ImportId) -> Result<(u32, ImportRoom)> {
    let status = stage.import(viewer, import).await?.status;
    let ImportStatus::Ready { existing, room, .. } = status else {
        bail!("{status:?}");
    };
    Ok((existing, room))
}

#[tokio::test]
async fn an_import_goes_only_where_its_owner_may_write() -> Result<()> {
    let stage = Stage::new().await?;
    let (people, pages) = (&stage.world.a, &stage.pages);
    let import = stage.ready(&people.member, &three()).await?;
    let other = stage.ready(&people.owner, &three()).await?;
    let page = |page_id| ParentRef::Page { page_id };
    let nowhere = ParentRef::Space {
        space_id: SpaceId::generate(),
    };
    for (parent, refused) in [
        (pages.closed.top(), ApiErrorCode::NotFound),
        (nowhere, ApiErrorCode::NotFound),
        (page(PageId::generate()), ApiErrorCode::NotFound),
        (page(pages.trashed), ApiErrorCode::PageTrashed),
    ] {
        let started = stage.start(&people.member, import, &into(parent)).await?;
        assert_eq!(code(started), Some(refused), "{parent:?}");
    }
    let start = into(page(pages.child));
    // An admin sees it, and it is not theirs.
    let theirs = stage.start(&people.admin, import, &start).await?;
    assert_eq!(code(theirs), Some(ApiErrorCode::NotYourImport));
    let unknown = stage.start(&people.guest, import, &start).await?;
    assert_eq!(
        code(unknown),
        Some(ApiErrorCode::Forbidden),
        "a guest imports nothing"
    );
    let waits = stage.import(&people.member, import).await?.status;
    assert!(matches!(waits, ImportStatus::Ready { .. }), "{waits:?}");

    let started = stage.start(&people.member, import, &start).await??;
    let ImportStatus::Running {
        root_page_id,
        done,
        total,
    } = started.status
    else {
        panic!("{started:?}");
    };
    assert_eq!((done, total), (0, 3));
    let root =
        "SELECT title || ' by ' || (created_by = $2::uuid)::text || ' in ' || parent_id::text
                  FROM pages WHERE id = $1::uuid";
    let ids = [root_page_id.0.to_string(), people.member.id.0.to_string()];
    let root = stage.test_db.texts(root, &[&ids[0], &ids[1]]).await?;
    let expected = format!("Imported from Trilium by true in {}", pages.child.0);
    assert_eq!(root, [Some(expected)]);
    let twice = stage.start(&people.member, import, &start).await?;
    assert_eq!(code(twice), Some(ApiErrorCode::Conflict));
    // One at a time in a workspace.
    let second = stage.start(&people.owner, other, &start).await?;
    assert_eq!(code(second), Some(ApiErrorCode::ImportRunning));
    stage.end().await
}

/// Everything that comes out of the archive would be public, and nobody has read it there yet.
#[tokio::test]
async fn an_import_below_a_public_page_takes_a_yes() -> Result<()> {
    let stage = Stage::new().await?;
    let (people, page_id) = (&stage.world.a, stage.pages.root);
    let links = PublicLinks::new(&stage.test_db, people);
    links
        .publish(page_id, &people.owner, PublicReach::PageAndBelow)
        .await?;
    let import = stage.ready(&people.member, &three()).await?;
    let there = into(ParentRef::Page { page_id });
    let refused = stage.start(&people.member, import, &there).await?;
    assert_eq!(code(refused), Some(ApiErrorCode::WouldBePublic));
    let agreeing = stage.scope(&people.member).await?;
    let agreeing = agreeing.publishing(PublicConsent::Accept);
    stage.db.start_import(&agreeing, import, &there).await?;
    stage.end().await
}

/// That they may only read the place is true as well, and no reason to choose another one.
#[tokio::test]
async fn an_admin_hears_that_an_import_is_somebody_elses() -> Result<()> {
    let stage = Stage::new().await?;
    let people = &stage.world.a;
    let import = stage.ready(&people.member, &three()).await?;
    let only_read = "UPDATE access_grants SET level = 10";
    stage.test_db.run(only_read, &[]).await?;
    let start = into(stage.pages.team.top());
    for (who, reason) in [
        (&people.admin, ApiErrorCode::NotYourImport),
        (&people.member, ApiErrorCode::Forbidden),
    ] {
        let refused = stage.start(who, import, &start).await?;
        assert_eq!(code(refused), Some(reason));
    }
    stage.end().await
}

#[tokio::test]
async fn labels_become_tags_or_nothing_is_started() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let import = stage
        .ready_with(member, &three(), &["Food", "Trip"])
        .await?;
    let start = |tags: &[&str]| {
        let tags = tags.iter().map(|tag| (*tag).to_owned().try_into());
        anyhow::Ok(StartImport {
            tags: tags.collect::<Result<_, _>>()?,
            ..into(stage.pages.team.top())
        })
    };
    let unknown = stage
        .start(member, import, &start(&["Food", "Work"])?)
        .await?;
    assert_eq!(code(unknown), Some(ApiErrorCode::BadRequest));
    // As many tags as there may be, and one of them is "food".
    let full = "WITH property AS (
                  INSERT INTO properties (workspace_id, id, name, type, role)
                  VALUES ($1::uuid, uuidv7(), 'Tags', 'multi_select', 'tags') RETURNING id
                ) INSERT INTO property_options (workspace_id, property_id, id, name, color, position)
                  SELECT $1::uuid, id, uuidv7(), CASE n WHEN 1 THEN 'food' ELSE 'tag ' || n END, 'blue',
                         'd' || lpad(n::text, 4, '0')
                    FROM property, generate_series(1, 5000) AS n";
    let workspace = stage.world.a.id.0.to_string();
    stage.test_db.run(full, &[&workspace]).await?;
    let too_many = stage
        .start(member, import, &start(&["Food", "Trip"])?)
        .await?;
    assert_eq!(code(too_many), Some(ApiErrorCode::Conflict));
    let roots = "SELECT id::text FROM pages WHERE title = 'Imported from Trilium'";
    assert!(
        stage.texts(roots).await?.is_empty(),
        "nothing of it is stored"
    );

    stage.start(member, import, &start(&["Food"])?).await??;
    let choices = "SELECT o.name FROM imports i
                     JOIN property_options o ON o.id = (i.choices #>> '{tags,0,tag}')::uuid
                    WHERE i.choices #>> '{tags,0,label}' = 'Food'";
    assert_eq!(
        stage.texts(choices).await?,
        ["food"],
        "the tag that was there"
    );
    stage.end().await
}

#[tokio::test]
async fn an_import_that_does_not_fit_is_not_started() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let (item, read) = with_files(note(0, "a", None), &[2 << 20], &[("x", 3 << 20)]);
    let import = stage.ready_from(member, (&[item], &[read]), &[]).await?;
    let quota = "UPDATE instance_settings SET workspace_quota_bytes = 4194304";
    stage.test_db.run(quota, &[]).await?;
    let mut start = into(stage.pages.team.top());
    start.unlinked_attachments = UnlinkedChoice::Append;
    let refused = stage.start(member, import, &start).await?;
    assert_eq!(code(refused), Some(ApiErrorCode::QuotaExceeded));
    start.unlinked_attachments = UnlinkedChoice::Leave;
    stage.start(member, import, &start).await??;
    stage.end().await
}

/// The files of notes that are there already need no room.
#[tokio::test]
async fn an_import_needs_room_for_what_is_new() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let large = with_files(note(0, "a", None), &[2 << 20], &[("x", 3 << 20)]);
    let items = [large, with_files(note(1, "b", None), &[1 << 20], &[])];
    let (items, read): (Vec<_>, Vec<_>) = items.into_iter().unzip();
    let first = (&items[..1], &read[..1]);
    let first = stage.ready_from(member, first, &[]).await?;
    let room = told(&stage, member, first).await?.1;
    assert_eq!((room.files_mib, room.unlinked_files_mib), (2, 3));
    stage.run(member, first, &items[..1]).await?;
    let second = stage.ready_from(member, (&items, &read), &[]).await?;
    let (existing, room) = told(&stage, member, second).await?;
    assert_eq!(existing, 1);
    assert_eq!((room.files_mib, room.unlinked_files_mib), (1, 0));
    let quota = "UPDATE instance_settings SET workspace_quota_bytes = 2621440";
    stage.test_db.run(quota, &[]).await?;
    let mut start = into(stage.pages.team.top());
    start.unlinked_attachments = UnlinkedChoice::Append;
    let started = stage.start(member, second, &start).await??;
    let ImportStatus::Running { total, .. } = started.status else {
        bail!("{started:?}");
    };
    assert_eq!(total, 1, "the other one is there");
    stage.end().await
}

#[tokio::test]
async fn the_same_export_twice_adds_no_page() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let first = stage.ready(member, &three()).await?;
    let root = stage.run(member, first, &three()).await?;
    let before = stage.imported().await?;
    assert_eq!(
        before,
        [
            "Title of a in Imported from Trilium",
            "Title of c in Imported from Trilium",
            "Title of b in Title of a",
        ]
    );

    // With one more, below one that is there.
    let mut again = three().to_vec();
    again.push(note(3, "d", Some(1)));
    let second = stage.ready(member, &again).await?;
    assert_eq!(told(&stage, member, second).await?.0, 3);
    let new_root = stage.run(member, second, &again).await?;
    assert_ne!(root, new_root);
    assert_eq!(existing(&stage, member, second).await?, [0, 1, 2]);
    let ImportStatus::Done { outcome, .. } = stage.import(member, second).await?.status else {
        panic!("not done");
    };
    assert_eq!((outcome.imported, outcome.existing), (1, 3));
    let mut with_it = before.clone();
    with_it.push("Title of d in Title of b".to_owned());
    assert_eq!(stage.imported().await?, with_it);

    // What went to the trash comes again, and what is below it.
    let trash = "UPDATE pages SET trashed_at = now(), trash_root_id = $1::uuid
                  WHERE id = $1::uuid OR parent_id = $1::uuid";
    let a = "SELECT page_id::text FROM import_items WHERE source_id = 'a' AND state = 'imported'";
    let a = stage.texts(a).await?.pop().context("a")?;
    stage.test_db.run(trash, &[&a]).await?;
    let third = stage.ready(member, &three()).await?;
    assert_eq!(told(&stage, member, third).await?.0, 1);
    stage.run(member, third, &three()).await?;
    assert_eq!(existing(&stage, member, third).await?, [2]);
    stage.end().await
}

/// Otherwise the result would tell them that somebody else has imported the same notes.
#[tokio::test]
async fn somebody_else_gets_pages_of_their_own_and_no_hint() -> Result<()> {
    let stage = Stage::new().await?;
    let (people, pages) = (&stage.world.a, &stage.pages);
    let first = stage.ready(&people.admin, &three()).await?;
    stage.run(&people.admin, first, &three()).await?;
    // Only the admin can open them now.
    let hide = "UPDATE pages p SET space_id = $1::uuid, access_list_id = $2::uuid,
                       parent_id = CASE WHEN title = 'Title of b' THEN parent_id END,
                       position = 'a' || p.id::text
                 WHERE id IN (SELECT page_id FROM import_items WHERE state = 'imported')";
    let closed = [
        pages.closed.id.0.to_string(),
        pages.closed.list.0.to_string(),
    ];
    stage.test_db.run(hide, &[&closed[0], &closed[1]]).await?;

    let theirs = stage.ready(&people.member, &three()).await?;
    // It is about what they can open, whoever asks.
    for viewer in [&people.member, &people.admin] {
        assert_eq!(told(&stage, viewer, theirs).await?.0, 0);
    }
    let again = stage.ready(&people.admin, &three()).await?;
    assert_eq!(told(&stage, &people.admin, again).await?.0, 3);
    let mut start = into(pages.private.top());
    start.unlinked_attachments = UnlinkedChoice::Append;
    let started = stage.start(&people.member, theirs, &start).await??;
    let ImportStatus::Running { done, total, .. } = &started.status else {
        panic!("{started:?}");
    };
    assert_eq!((*done, *total), (0, 3), "all of them are to be made");
    assert!(existing(&stage, &people.member, theirs).await?.is_empty());
    let scope = stage.scope(&people.member).await?;
    let items = stage
        .db
        .import_items(&scope, theirs, (None, None), PartOf::default())
        .await?;
    let hidden = stage
        .texts("SELECT p.id::text FROM pages p WHERE title LIKE 'Title of %'")
        .await?;
    assert_eq!(hidden.len(), 3);
    let said = format!("{started:?} {items:?}");
    assert!(
        hidden.iter().all(|page| !said.contains(page.as_str())),
        "{said}"
    );
    stage.end().await
}

/// Every Trilium has a note with the id `root`, and two people import theirs.
#[tokio::test]
async fn the_root_of_another_collection_is_another_note() -> Result<()> {
    let stage = Stage::new().await?;
    let (admin, member) = (&stage.world.a.admin, &stage.world.a.member);
    let ours = [note(0, "root", None), note(1, "a", Some(0))];
    let theirs = [note(0, "root", None), note(1, "b", Some(0))];
    let first = stage.ready(admin, &ours).await?;
    stage.run(admin, first, &ours).await?;
    let second = stage.ready(member, &theirs).await?;
    stage.run(member, second, &theirs).await?;
    assert!(existing(&stage, member, second).await?.is_empty());
    let third = stage.ready(member, &theirs).await?;
    stage.run(member, third, &theirs).await?;
    assert_eq!(existing(&stage, member, third).await?, [0, 1]);
    stage.end().await
}

/// A page without its content is made again when the next export has it.
#[tokio::test]
async fn a_note_that_failed_is_imported_again_once_it_can_be() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let items = [note(0, "a", None)];
    let mut hopeless = [read_note(&items[0])];
    hopeless[0].is_hopeless = true;
    let first = stage.ready_from(member, (&items, &hopeless), &[]).await?;
    stage.run(member, first, &items).await?;
    stage
        .test_db
        .run("UPDATE import_items SET state = 'failed'", &[])
        .await?;
    let same = stage.ready_from(member, (&items, &hopeless), &[]).await?;
    stage.run(member, same, &items).await?;
    assert_eq!(existing(&stage, member, same).await?, [0]);
    let whole = [note(0, "a", None)];
    let better = stage.ready(member, &whole).await?;
    stage.run(member, better, &whole).await?;
    assert!(existing(&stage, member, better).await?.is_empty());
    stage.end().await
}

/// Making it again would give them two of each, one of which nobody has told them of.
#[tokio::test]
async fn a_page_that_one_can_only_read_is_there_as_well() -> Result<()> {
    let stage = Stage::new().await?;
    let (admin, member) = (&stage.world.a.admin, &stage.world.a.member);
    let items = [note(0, "a", None), note(1, "b", None)];
    let first = stage.ready(admin, &items).await?;
    stage.run(admin, first, &items).await?;
    let only_read =
        "UPDATE access_grants SET level = 10 WHERE user_id IS NULL AND group_id IS NULL";
    stage.test_db.run(only_read, &[]).await?;
    let second = stage.ready(member, &items).await?;
    assert_eq!(told(&stage, member, second).await?.0, 2);
    let gone = "DELETE FROM access_grants WHERE user_id IS NULL AND group_id IS NULL";
    stage.test_db.run(gone, &[]).await?;
    assert_eq!(told(&stage, member, second).await?.0, 0);
    stage.end().await
}

/// Whoever made them. The id of a page that they cannot open would say that it is there.
#[tokio::test]
async fn links_lead_to_earlier_pages_that_the_importer_can_open() -> Result<()> {
    let stage = Stage::new().await?;
    let (admin, member) = (&stage.world.a.admin, &stage.world.a.member);
    let items = [note(0, "a", None), note(1, "b", None)];
    let first = stage.ready(admin, &items).await?;
    stage.run(admin, first, &items).await?;
    stage.upload(member).await?;
    let job = stage.job().await?;
    let known = async || {
        let pages = stage.db.earlier_pages(&job).await?;
        let mut notes: Vec<_> = pages.into_iter().map(|(note, _)| note).collect();
        notes.sort();
        anyhow::Ok(notes)
    };
    assert_eq!(known().await?, ["a", "b"]);
    let hide = "UPDATE pages SET space_id = $1::uuid, access_list_id = $2::uuid, parent_id = NULL,
                       position = 'a' || id::text
                 WHERE title = 'Title of a'";
    let closed = stage.pages.closed;
    let [space, list] = [closed.id.0, closed.list.0].map(|id| id.to_string());
    stage.test_db.run(hide, &[&space, &list]).await?;
    assert_eq!(known().await?, ["b"]);
    stage.end().await
}

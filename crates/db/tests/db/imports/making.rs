//! Making the pages of an import, all of a batch or nothing.

use anyhow::{Context as _, Result};
use sha2::{Digest as _, Sha256};
use zettel_api::{
    Block, BlockColor, BlockContent, ImportItemState, ImportProblem, ImportStatus, ImportWarning,
    PageId, WarningCount,
};
use zettel_db::DbError;
use zettel_db::body::Fenced;
use zettel_db::imports::{ImportedPage, NewItem, NewItemState, Progress};
use zettel_test_support::fixtures::{Tags, paragraph};

use super::support::{Stage, file, note, page_of, page_with, put, read_note, report, text};
use crate::support::eventually;

fn id(item: &NewItem) -> PageId {
    match item.state {
        NewItemState::Pending { page, .. } => page,
        NewItemState::Skipped(_) | NewItemState::CloneOf(_) => PageId::generate(),
    }
}

fn link_to(page_id: PageId) -> Block {
    Block::new(BlockContent::PageLink { page_id })
}

/// How many pages, files, bodies, tags and links there are.
async fn picture(stage: &Stage) -> Result<[usize; 5]> {
    let mut counts = [0; 5];
    for (count, sql) in counts.iter_mut().zip([
        "SELECT id::text FROM pages",
        "SELECT id::text FROM files",
        "SELECT page_id::text FROM page_doc",
        "SELECT option_id::text FROM property_values",
        "SELECT target_page_id::text FROM page_link",
    ]) {
        *count = stage.texts(sql).await?.len();
    }
    Ok(counts)
}

#[tokio::test]
async fn a_batch_is_stored_as_a_whole_and_once() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let items = [
        note(0, "a", None),
        note(1, "b", Some(0)),
        note(2, "c", None),
    ];
    let import = stage.ready(member, &items).await?;
    let (job, root) = stage.started(member, import).await?;
    let tags = Tags::new(&stage.test_db, &stage.world.a).await?;
    let tag = tags.tag("food", BlockColor::Blue, &[]).await?;
    let [before, ..] = picture(&stage).await?;

    // Two files with the same bytes in one batch, and one that the workspace has already.
    let sizes = [5, 5, 300_000];
    let large = vec![7; 300_000];
    let batch = async || {
        let room = stage.db.take_import_room(&job, &sizes).await?;
        let mut room = room.context("it is over")?.into_iter();
        let mut next = || room.next().context("room");
        // One in the same batch, one that is still to come, and one that never comes.
        let blocks = vec![
            paragraph("x"),
            link_to(id(&items[1])),
            link_to(id(&items[2])),
            link_to(PageId::generate()),
        ];
        let mut first = page_with(&items[0], &[root], blocks)?;
        first.tags = vec![tag, zettel_api::TagId::generate()];
        let mut second = page_of(&items[1], &[id(&items[0]), root])?;
        second.warnings = vec![WarningCount {
            warning: ImportWarning::ColorChanged,
            count: 2,
        }];
        for bytes in [&b"equal"[..], b"equal", &large] {
            let incoming = next()?;
            let stored = put(&incoming, bytes).await?;
            // Two of them are on the second page.
            let page = match first.text.files.is_empty() {
                true => &mut first,
                false => &mut second,
            };
            page.text.files.push(file("a.bin", incoming, stored)?);
        }
        anyhow::Ok([first, second])
    };
    let pages = batch().await?;
    // The one that goes in a page that is no page here: all of it is undone.
    let lost = page_of(&items[2], &[PageId::generate()])?;
    let mut with_lost: Vec<ImportedPage> = pages.into_iter().collect();
    with_lost.push(lost);
    let refused = stage
        .db
        .commit_import_pages(&stage.writer, &job, &with_lost)
        .await;
    assert!(matches!(refused, Err(DbError::Refused(_))), "{refused:?}");
    assert_eq!(picture(&stage).await?, [before, 0, 0, 0, 0]);
    drop(with_lost);
    eventually(async || {
        Ok(stage
            .texts("SELECT id::text FROM blobs WHERE state = 'uploading'")
            .await?
            .is_empty())
    })
    .await?;

    let pages = batch().await?;
    let commit = async || {
        stage
            .db
            .commit_import_pages(&stage.writer, &job, &pages)
            .await
    };
    assert_eq!(commit().await?, Progress::Stored);
    let once = picture(&stage).await?;
    assert_eq!(once, [before + 2, 3, 2, 1, 1]);
    // Also the page that everything is in. Nobody has edited them, and whoever imported them has made them.
    let made = "SELECT id::text FROM pages WHERE edited_via = 'import' AND edited_by = created_by";
    assert_eq!(stage.texts(made).await?.len(), 3);
    // The answer was lost, and it is sent again.
    assert_eq!(commit().await?, Progress::Stored);
    assert_eq!(picture(&stage).await?, once);

    let blobs =
        "SELECT size_bytes || ' ' || charged_bytes || ' ' || state FROM blobs WHERE state = 'ready'
                  ORDER BY size_bytes";
    assert_eq!(
        stage.texts(blobs).await?,
        ["5 131072 ready", "300000 327680 ready"]
    );
    let sums = "SELECT encode(sha256(data), 'hex') FROM blob_chunks WHERE blob_id IN
                  (SELECT id FROM blobs WHERE size_bytes = 5 AND state = 'ready')";
    assert_eq!(stage.texts(sums).await?, [hex(&Sha256::digest(b"equal"))]);

    let scope = stage.scope(member).await?;
    let listed = stage
        .db
        .import_items(&scope, import, (None, None), None)
        .await?
        .items;
    let states: Vec<_> = listed.iter().map(|item| item.state).collect();
    let imported = |item| ImportItemState::Imported { page_id: id(item) };
    assert_eq!(
        states,
        [
            imported(&items[0]),
            imported(&items[1]),
            ImportItemState::Pending
        ]
    );
    assert_eq!(listed[1].warnings.len(), 1);
    let running = stage.import(member, import).await?.status;
    assert!(
        matches!(
            running,
            ImportStatus::Running {
                done: 2,
                total: 3,
                ..
            }
        ),
        "{running:?}"
    );

    let last = [page_of(&items[2], &[root])?];
    let _ = stage
        .db
        .commit_import_pages(&stage.writer, &job, &last)
        .await?;
    stage.end_run(&job).await?;
    let links = "SELECT source.title || ' to ' || target.title FROM page_link l
                   JOIN pages source ON source.id = l.source_page_id
                   JOIN pages target ON target.id = l.target_page_id ORDER BY 1";
    assert_eq!(
        stage.texts(links).await?,
        ["Title of a to Title of b", "Title of a to Title of c"]
    );
    let wrong = stage
        .texts("SELECT id::text FROM pages_with_wrong_list")
        .await?;
    assert!(wrong.is_empty(), "{wrong:?}");
    stage.end().await
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// They have changed the page by then, and what they wrote counts.
#[tokio::test]
async fn a_link_that_somebody_has_taken_out_is_not_put_back() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let items = [note(0, "a", None), note(1, "b", None), note(2, "c", None)];
    let import = stage.ready(member, &items).await?;
    let (job, root) = stage.started(member, import).await?;
    for item in &items {
        let page = page_with(item, &[root], vec![link_to(id(&items[2]))])?;
        let _ = stage
            .db
            .commit_import_pages(&stage.writer, &job, &[page])
            .await?;
    }
    // The first page names nobody any more, and the second one still does, once as a link and in capitals.
    let link = format!(
        r#"[{{"content": {{"text": [{{"marks": [{{"href": "zettel:page/{}"}}]}}]}}}}]"#,
        id(&items[2]).0.to_string().to_uppercase()
    );
    let edit = "UPDATE page_projection SET blocks = $2::jsonb, projected_at = now()
                 WHERE page_id = $1::uuid";
    for (item, blocks) in items.iter().zip(["[]", &link]) {
        let page = id(item).0.to_string();
        stage.test_db.run(edit, &[&page, blocks]).await?;
    }
    stage.end_run(&job).await?;
    let sources =
        "SELECT p.title FROM page_link l JOIN pages p ON p.id = l.source_page_id ORDER BY 1";
    assert_eq!(stage.texts(sources).await?, ["Title of b", "Title of c"]);
    stage.end().await
}

/// The clean-up, or a disk, has taken a part of it. A page with half a picture would be worse than none.
#[tokio::test]
async fn a_file_of_which_a_part_is_missing_makes_no_page() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let items = [note(0, "a", None)];
    let import = stage.ready(member, &items).await?;
    let (job, root) = stage.started(member, import).await?;
    let bytes = vec![7; 300_000];
    let room = stage.db.take_import_room(&job, &[300_000]).await?;
    let incoming = room.context("it is over")?.remove(0);
    let stored = put(&incoming, &bytes).await?;
    let lose = "DELETE FROM blob_chunks WHERE seq = 1";
    stage.test_db.run(lose, &[]).await?;
    let mut page = page_of(&items[0], &[root])?;
    page.text.files.push(file("a.bin", incoming, stored)?);
    let made = stage
        .db
        .commit_import_pages(&stage.writer, &job, &[page])
        .await;
    assert!(matches!(made, Err(DbError::Internal(_))), "{made:?}");
    let pages = "SELECT title FROM pages WHERE title LIKE 'Title of%'";
    assert!(stage.texts(pages).await?.is_empty());
    stage.end().await
}

/// What is made from a page after an edit locks its row. If the last links did not wait for that, they would put back
/// one that is being taken out.
#[tokio::test]
async fn the_last_links_wait_for_whoever_is_at_the_page() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let items = [note(0, "a", None), note(1, "b", None)];
    let import = stage.ready(member, &items).await?;
    let (job, root) = stage.started(member, import).await?;
    for (item, to) in items.iter().zip([Some(&items[1]), None]) {
        let blocks = to.map(|to| link_to(id(to))).into_iter().collect();
        let pages = [page_with(item, &[root], blocks)?];
        let made = stage.db.commit_import_pages(&stage.writer, &job, &pages);
        assert_eq!(made.await?, Progress::Stored);
    }
    let mut edit = stage.test_db.pool().begin().await?;
    for sql in [
        "SELECT 1 FROM pages WHERE id = $1 FOR NO KEY UPDATE",
        "UPDATE page_projection SET blocks = '[]', projected_at = now() WHERE page_id = $1",
    ] {
        let edited = sqlx::query(sql).bind(id(&items[0]).0);
        edited.execute(&mut *edit).await?;
    }
    let link = async {
        stage.link(&job).await?;
        anyhow::Ok(())
    };
    let end_the_edit = async {
        let waits = "SELECT pid::text FROM pg_stat_activity
                      WHERE datname = current_database() AND wait_event_type = 'Lock'";
        // Without a lock nobody would ever wait: then this ends with what the links have come to.
        for _ in 0..200 {
            if !stage.texts(waits).await?.is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        edit.commit().await?;
        anyhow::Ok(())
    };
    tokio::try_join!(link, end_the_edit)?;
    let links = "SELECT source_page_id::text FROM page_link";
    assert_eq!(stage.texts(links).await?, Vec::<String>::new());
    stage.end().await
}

/// Somebody tidies up while it runs.
#[tokio::test]
async fn a_page_whose_parent_is_gone_goes_further_up() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let items = [
        note(0, "a", None),
        note(1, "b", Some(0)),
        note(2, "c", Some(1)),
    ];
    let import = stage.ready(member, &items).await?;
    let (job, root) = stage.started(member, import).await?;
    let first = [
        page_of(&items[0], &[root])?,
        page_of(&items[1], &[id(&items[0]), root])?,
    ];
    let _ = stage
        .db
        .commit_import_pages(&stage.writer, &job, &first)
        .await?;
    let trash = "UPDATE pages SET trashed_at = now(), trash_root_id = id WHERE id = $1::uuid";
    stage
        .test_db
        .run(trash, &[&id(&items[1]).0.to_string()])
        .await?;
    let last = [page_of(&items[2], &[id(&items[1]), id(&items[0]), root])?];
    let _ = stage
        .db
        .commit_import_pages(&stage.writer, &job, &last)
        .await?;
    let place = "SELECT above.title FROM pages p JOIN pages above ON above.id = p.parent_id
                  WHERE p.title = 'Title of c'";
    assert_eq!(stage.texts(place).await?, ["Title of a"]);
    let warned = "SELECT warnings::text FROM import_items WHERE source_id = 'c'";
    assert_eq!(
        stage.texts(warned).await?,
        [r#"[{"count": 1, "warning": "parent_not_imported"}]"#]
    );
    stage.end().await
}

#[tokio::test]
async fn a_server_that_is_not_the_newest_makes_no_pages() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let items = [note(0, "a", None)];
    let import = stage.ready(member, &items).await?;
    let (job, root) = stage.started(member, import).await?;
    assert!(stage.db.is_import_due(&job).await?);
    let next = "UPDATE server_writer SET epoch = uuidv7()";
    stage.test_db.run(next, &[]).await?;
    let pages = [page_of(&items[0], &[root])?];
    let refused = stage
        .db
        .commit_import_pages(&stage.writer, &job, &pages)
        .await;
    let Err(DbError::Internal(cause)) = refused else {
        panic!("{refused:?}");
    };
    assert!(cause.is::<Fenced>(), "{cause:?}");
    assert!(stage.imported().await?.is_empty());
    let claimed = stage.db.claim_import(&stage.writer).await;
    let Err(DbError::Internal(cause)) = claimed else {
        panic!("{claimed:?}");
    };
    assert!(cause.is::<Fenced>(), "{cause:?}");
    stage.end().await
}

/// The one before it may still be busy with the archive, and does not know that it is not the server any more.
#[tokio::test]
async fn what_another_server_has_claimed_is_not_touched_by_the_one_before() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let items = [note(0, "a", None)];
    stage.upload(member).await?;
    let old = stage.job().await?;
    let take = "UPDATE imports SET taken_by = uuidv7()";
    stage.test_db.run(take, &[]).await?;
    let ours = "INSERT INTO import_items (workspace_id, import_id, ordinal, source_id, title, note_type, state,
                                          skip_reason)
                SELECT workspace_id, id, 0, 'theirs', '', '', 'skipped', 'script' FROM imports";
    stage.test_db.run(ours, &[]).await?;
    let stored = stage.db.store_import_items(&old, &items).await?;
    let listed = stage.db.finish_listing(&old, &report(&[])?).await?;
    let read = [read_note(&items[0])];
    let read = stage.db.store_read_notes(&old, &read).await?;
    let ready = stage.db.finish_analysis(&old).await?;
    assert_eq!([stored, listed, read, ready], [Progress::Over; 4]);
    assert!(!stage.db.is_import_due(&old).await?);
    let failed = stage.db.fail_import(&old, ImportProblem::Internal).await?;
    assert_eq!(failed, Progress::Over);
    assert_eq!(
        stage.texts("SELECT source_id FROM import_items").await?,
        ["theirs"]
    );

    let start = "UPDATE imports SET status = 'importing', root_page_id = $1::uuid, taken_by = NULL,
                        choices = '{\"tags\": [], \"unlinked_attachments\": \"leave\"}', report = '{}'";
    let root = stage.pages.root;
    stage.test_db.run(start, &[&root.0.to_string()]).await?;
    let old = stage.job().await?;
    let room = stage
        .db
        .take_import_room(&old, &[5])
        .await?
        .context("it runs")?;
    stage.test_db.run(take, &[]).await?;
    let pages = [page_of(&items[0], &[root])?];
    let made = stage
        .db
        .commit_import_pages(&stage.writer, &old, &pages)
        .await?;
    assert_eq!(made, Progress::Over);
    assert!(stage.db.take_import_room(&old, &[5]).await?.is_none());
    stage.db.drop_import_leftovers(&old).await?;
    let on_their_way = "SELECT id::text FROM blobs WHERE state = 'uploading'";
    assert_eq!(stage.texts(on_their_way).await?.len(), room.len());
    assert_eq!(stage.db.finish_import(&old).await?, Progress::Over);
    stage.end().await
}

/// All of its pages come together, right below the first, and their links too.
#[tokio::test]
async fn a_note_that_goes_on_in_other_pages_has_all_of_them_and_their_links() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let items = [
        note(0, "a", None),
        note(1, "b", Some(0)),
        note(2, "c", None),
    ];
    let import = stage.ready(member, &items).await?;
    let (job, root) = stage.started(member, import).await?;
    let (second, third) = (PageId::generate(), PageId::generate());
    // The third part names a note that comes later.
    let mut long = page_with(&items[0], &[root], vec![link_to(second)])?;
    long.goes_on = vec![
        text(
            second,
            "a (2)",
            vec![link_to(third), link_to(id(&items[0]))],
        )?,
        text(third, "a (3)", vec![link_to(id(&items[2]))])?,
    ];
    let first = [long, page_of(&items[1], &[id(&items[0]), root])?];
    let _ = stage
        .db
        .commit_import_pages(&stage.writer, &job, &first)
        .await?;
    // And again, because the answer was lost.
    let _ = stage
        .db
        .commit_import_pages(&stage.writer, &job, &first)
        .await?;
    let last = [page_of(&items[2], &[root])?];
    let _ = stage
        .db
        .commit_import_pages(&stage.writer, &job, &last)
        .await?;
    stage.end_run(&job).await?;

    let below = "SELECT p.title FROM pages p JOIN pages above ON above.id = p.parent_id
                  WHERE above.title = 'Title of a' ORDER BY p.position";
    assert_eq!(stage.texts(below).await?, ["a (2)", "a (3)", "Title of b"]);
    let links = "SELECT source.title || ' to ' || target.title FROM page_link l
                   JOIN pages source ON source.id = l.source_page_id
                   JOIN pages target ON target.id = l.target_page_id ORDER BY 1";
    assert_eq!(
        stage.texts(links).await?,
        [
            "Title of a to a (2)",
            "a (2) to Title of a",
            "a (2) to a (3)",
            "a (3) to Title of c"
        ]
    );
    let ImportStatus::Done { outcome, .. } = stage.import(member, import).await?.status else {
        panic!("not done");
    };
    assert_eq!(outcome.imported, 3, "notes, not pages");
    stage.end().await
}

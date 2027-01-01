//! How much Postgres reads when a large import is started and ended. Not how long it takes, which depends on
//! the machine: a statement that compares every note with every other is found here. The notes have been stored
//! a moment before, so Postgres does not know how many there are.

use anyhow::{Context as _, Result, ensure};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use zettel_api::{ImportStatus, PartOf};
use zettel_db::Db;
use zettel_db::imports::Progress;
use zettel_test_support::fixtures::Databases;

use super::support::{Stage, file, into, note, page_of, put};
use crate::support::scope;

const NOTES: i32 = 5_000;

/// An import that is done, with a page for each note, and another one of the same notes that waits. Each note
/// names the one after it, and an option of a property of the workspace.
///
/// Each row is written once, as it is to be (`Before`). One that is changed or deleted afterwards leaves what it was, which
/// counts as read for as long as anybody in the database could still see it.
const FILL: [&str; 6] = [
    "ALTER TABLE import_items SET (autovacuum_enabled = false)",
    "ALTER TABLE pages SET (autovacuum_enabled = false)",
    "INSERT INTO blobs (workspace_id, id, store_id, state, size_bytes, charged_bytes, sha256, media_type)
     SELECT $1::uuid, uuidv7(), 1, 'archive', 0, 65536, sha256(''), 'application/zip'",
    "INSERT INTO imports (workspace_id, id, status, file_name, archive_id, report, created_by, ready_at,
                          root_page_id, choices, finished_at, outcome)
     SELECT b.workspace_id, uuidv7(), status, status, CASE status WHEN 'ready' THEN b.id END,
            jsonb_build_object('notes_in_export', 0, 'importable', 0, 'skipped', 0, 'skipped_by', '[]'::jsonb, 'clones', 0, 'files', 0,
              'unlinked_attachments', 0, 'copied_attachments', 0, 'unresolved_links', 0, 'kept_attributes', 0, 'record_mib', 0, 'by_type', '[]'::jsonb,
              'labels', '{\"is\": \"private\"}'::jsonb, 'warnings', '[]'::jsonb), $1::uuid, now(),
            $2::uuid, '{\"tags\": [], \"unlinked_attachments\": \"leave\"}', now(),
            '{\"imported\": 0, \"existing\": 0, \"skipped\": 0, \"failed\": 0, \"warnings\": []}'
       FROM blobs b, unnest(ARRAY['ready', 'done']) AS status WHERE b.state = 'archive'",
    "WITH made AS MATERIALIZED (
       SELECT uuidv7() AS id, n FROM generate_series(1, $4::int) AS n
     ), stored AS (
       INSERT INTO pages (workspace_id, id, space_id, position, access_list_id, title)
       SELECT $1::uuid, CASE WHEN $5 = 'Cancelled' THEN uuidv7() ELSE id END, $2::uuid, 'd' || lpad(n::text, 4, '0'), $3::uuid, n::text FROM made
     ) INSERT INTO import_items (workspace_id, import_id, ordinal, source_id, title, note_type, state, page_id, needs,
                                 links_ahead, ahead_weight, values_ahead)
       SELECT i.workspace_id, i.id, made.n, 'note' || made.n, '', 'text',
              CASE WHEN i.status = 'done' AND $5 <> 'Cancelled' THEN 'imported' ELSE 'pending' END, made.id,
              '[{\"name\": \"Status\", \"kind\": \"select\", \"yields\": false, \"uses\": 1, \"options\": [\"Done\"]}]',
              CASE WHEN ahead.waits THEN ARRAY[uuidv7()] ELSE '{}' END, CASE WHEN ahead.waits THEN 1 ELSE 0 END,
              CASE WHEN ahead.waits THEN jsonb_build_array(
                jsonb_build_object('value', jsonb_build_object('page', made.id, 'property', uuidv7(), 'home', uuidv7(),
                  'cell', jsonb_build_object('pages', jsonb_build_array(uuidv7()))))) ELSE '[]' END
         FROM made, imports i, LATERAL (SELECT i.status = 'done' AND $5 = 'Existing' AS waits) AS ahead
        WHERE i.status = 'ready' OR $5 <> 'Nothing'",
    "INSERT INTO page_projection (workspace_id, page_id, generation, seq, writer, projector_version, blocks,
                                  search_text, projected_at)
     SELECT workspace_id, id, 1, 1, uuidv7(), 1, '[]', '', created_at FROM pages WHERE title ~ '^[0-9]+$'",
];

/// The rows of notes, pages and files that were read so far.
async fn read(pool: &PgPool) -> Result<i64> {
    sqlx::query("SELECT pg_stat_force_next_flush()")
        .execute(pool)
        .await?;
    let read = sqlx::query_scalar(
        "SELECT (SELECT sum(seq_tup_read) FROM pg_stat_user_tables
                  WHERE relname IN ('pages', 'import_items', 'blobs', 'files'))::bigint
              + (SELECT sum(idx_tup_read) FROM pg_stat_user_indexes
                  WHERE relname IN ('pages', 'import_items', 'blobs', 'files'))::bigint",
    );
    Ok(read.fetch_one(pool).await?)
}

#[tokio::test]
async fn a_large_import_looks_at_each_note_a_few_times() -> Result<()> {
    for before in [
        Before::Nothing,
        Before::Done,
        Before::Existing,
        Before::Cancelled,
    ] {
        a_large_import(before)
            .await
            .with_context(|| format!("{before:?}"))?;
    }
    Ok(())
}

/// What there is of the same notes in the workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Before {
    Nothing,
    /// Their pages, which are made anew all the same.
    Done,
    /// Their pages, each with a link to one that never came.
    Existing,
    /// The ids that their pages were to have. The workspace has as many pages that are none of these.
    Cancelled,
}

async fn a_large_import(before: Before) -> Result<()> {
    let are_there = before == Before::Existing;
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let workspace = a.id.0.to_string();
    let ids = [
        a.owner.id.0,
        pages.root.0,
        pages.team.id.0,
        pages.team.list.0,
    ];
    let [owner, root, space, list] = ids.map(|id| id.to_string());
    let (notes, there) = (NOTES.to_string(), format!("{before:?}"));
    let parameters: [&[&str]; 6] = [
        &[],
        &[],
        &[&workspace],
        &[&owner, &root],
        &[&workspace, &space, &list, &notes, &there],
        &[],
    ];
    // Somebody still sees everything as it was before, all the time. So Postgres never clears away what a change leaves, and
    // the most is counted each time, and not only when it happens to look at a table in that moment.
    let mut sees = stage.test_db.pool().begin().await?;
    for sql in [
        "SET TRANSACTION ISOLATION LEVEL REPEATABLE READ",
        "SELECT count(*) FROM pages",
    ] {
        sqlx::query(sql).execute(&mut *sees).await?;
    }
    for (sql, parameters) in FILL.into_iter().zip(parameters) {
        stage.test_db.run(sql, parameters).await?;
    }
    if before == Before::Cancelled {
        let cancelled = "UPDATE imports SET status = 'cancelled', made = 0 WHERE status = 'done'";
        stage.test_db.run(cancelled, &[]).await?;
    }
    // It lacks the option that each note names.
    let make = Databases::new(&stage.test_db, a);
    make.property(None, "Status", "select").await?;
    // Postgres has not looked at these since they were filled either, as in an import, and may not do so in the middle.
    for sql in [
        "ALTER TABLE page_link SET (autovacuum_enabled = false)",
        "ALTER TABLE page_projection SET (autovacuum_enabled = false)",
    ] {
        stage.test_db.run(sql, &[]).await?;
    }
    // One connection, whose reading is counted.
    let options = PgPoolOptions::new().max_connections(1);
    let pool = options.connect(&stage.test_db.url()).await?;
    let db = Db::from_pool(pool.clone());
    let owner = scope(&db, &a.owner, a.id).await?;
    let all = i64::from(NOTES);

    let earlier = read(&pool).await?;
    let waiting = db.imports(&owner, PartOf::default()).await?.items;
    let shown = read(&pool).await? - earlier;
    ensure!(shown < 20 * all, "showing reads {shown} rows");
    let waiting = waiting
        .iter()
        .find(|it| matches!(it.status, ImportStatus::Ready { .. }));
    let import = waiting.context("none waits")?.id;
    let earlier = read(&pool).await?;
    db.start_import(&owner, import, &into(pages.team.top()))
        .await?;
    let started = read(&pool).await? - earlier;
    ensure!(started < 20 * all, "starting reads {started} rows");

    // As if all of them had been made now, and named pages that came later.
    let made: [(&str, &[&str]); 2] = [
        (
            "INSERT INTO pages (workspace_id, id, space_id, position, access_list_id, title)
             SELECT n.workspace_id, n.page_id, $1::uuid, 'e' || lpad(n.ordinal::text, 4, '0'), $2::uuid, 'new'
               FROM import_items n WHERE n.state = 'pending' AND n.import_id = $3::uuid
                AND NOT EXISTS (SELECT 1 FROM pages p WHERE p.id = n.page_id)",
            &[&space, &list, &import.0.to_string()],
        ),
        (
            "UPDATE import_items n SET state = 'imported', links_ahead = ARRAY[(
                  SELECT o.page_id FROM import_items o WHERE o.import_id = n.import_id
                     AND o.ordinal = n.ordinal % $1::int + 1)]
                 WHERE import_id = $2::uuid",
            &[&notes, &import.0.to_string()],
        ),
    ];
    for (sql, parameters) in made.into_iter().filter(|_| !are_there) {
        stage.test_db.run(sql, parameters).await?;
    }
    let project = "INSERT INTO page_projection (workspace_id, page_id, generation, seq, writer, projector_version,
                                                blocks, search_text, projected_at)
                   SELECT workspace_id, id, 1, 1, uuidv7(), 1, '[]', '', created_at FROM pages WHERE title = 'new'
                   ON CONFLICT DO NOTHING";
    stage.test_db.run(project, &[]).await?;
    let job = db.claim_import(&stage.writer).await?;
    let job = job.context("none runs")?;
    let earlier = read(&pool).await?;
    let mut last = None;
    while let Some(linked) = db.link_import_pages(&job, last).await? {
        last = Some(linked);
    }
    assert_eq!(db.finish_import(&job).await?, Progress::Stored);
    let finished = read(&pool).await? - earlier;
    // It is 37 for each at most, with the rows that are gone, which are read again. To read all of them for each step would
    // be 25 more.
    ensure!(finished < 40 * all, "finishing reads {finished} rows");
    sees.rollback().await?;
    let links = stage
        .texts("SELECT source_page_id::text FROM page_link")
        .await?;
    let made = if are_there { 0 } else { NOTES };
    assert_eq!(links.len(), usize::try_from(made)?);
    db.close().await;
    stage.end().await
}

/// While it is stored, nobody else can make a page in the workspace.
#[tokio::test]
async fn a_note_with_many_pictures_looks_at_each_a_few_times() -> Result<()> {
    const PICTURES: u32 = 1_500;
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let items = [note(0, "a", None)];
    let import = stage.ready(member, &items).await?;
    let (job, root) = stage.started(member, import).await?;
    // Postgres has looked at the table when there was hardly anything in it.
    let looked = "ALTER TABLE blobs SET (autovacuum_enabled = false)";
    stage.test_db.run(looked, &[]).await?;
    stage.test_db.run("ANALYZE blobs", &[]).await?;
    let sizes = vec![4; usize::try_from(PICTURES)?];
    let room = stage.db.take_import_room(&job, &sizes).await?;
    let mut page = page_of(&items[0], &[root])?;
    for (number, incoming) in (0..PICTURES).zip(room.context("it runs")?) {
        // Every tenth is the same as another one.
        let bytes = (number - number % 10 / 9).to_le_bytes();
        let stored = put(&incoming, &bytes).await?;
        page.text.files.push(file("p.png", incoming, stored)?);
    }
    let before = read(stage.test_db.pool()).await?;
    let pages = [page];
    let made = stage
        .db
        .commit_import_pages(&stage.writer, &job, &pages)
        .await?;
    assert_eq!(made, Progress::Stored);
    stage.db.close().await;
    let read = read(stage.test_db.pool()).await? - before;
    ensure!(read < 30 * i64::from(PICTURES), "it reads {read} rows");
    let files = "SELECT count(DISTINCT blob_id) || ' of ' || count(*) FROM files";
    assert_eq!(stage.texts(files).await?, ["1350 of 1500"]);
    stage.end().await
}

/// Postgres counts each of the tables by itself. If it cannot count one of them, it still counts the others, and whoever
/// asked for it hears of no error: the pages are stored.
#[tokio::test]
async fn a_table_that_cannot_be_counted_keeps_no_other_from_it() -> Result<()> {
    let stage = Stage::new().await?;
    let gone = "ALTER TABLE page_link RENAME TO page_link_elsewhere";
    stage.test_db.run(gone, &[]).await?;
    stage.db.count_new_pages().await;
    let counted = "SELECT relname::text FROM pg_class
         WHERE relname IN ('pages', 'access_lists', 'property_values', 'page_link_elsewhere', 'page_projection', 'files', 'blobs',
                           'comments', 'comment_threads')
           AND reltuples >= 0 ORDER BY relname";
    let counted: Vec<_> = stage.test_db.texts(counted, &[]).await?;
    let counted: Vec<_> = counted.into_iter().flatten().collect();
    let expected = [
        "access_lists",
        "blobs",
        "comment_threads",
        "comments",
        "files",
        "page_projection",
        "pages",
        "property_values",
    ];
    assert_eq!(counted, expected);
    stage.test_db.close().await
}

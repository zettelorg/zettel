//! An import of a folder that somebody has imported before.

use anyhow::Result;
use zettel_api::{EarlierFolderChoice, StartImport, UnlinkedChoice};
use zettel_db::Scope;
use zettel_test_support::fixtures::Imports;

use super::Round;
use super::filled::Filled;

/// Goes on with the earlier import. That one is nearer than any other, so what is asked is about all of its notes.
pub(super) async fn imports(round: &mut Round, filled: &Filled, owner: &Scope) -> Result<()> {
    let (db, who) = (round.db().clone(), "a folder that comes again");
    let a = &filled.world.a;
    let import = Imports::new(&filled.test_db, a)
        .ready(&a.owner, "folder.zip")
        .await?;
    let id = import.0.to_string();
    filled.test_db.run(NOTES, &[&id]).await?;
    filled
        .test_db
        .run("ANALYZE imports, import_items", &[])
        .await?;
    round
        .ask((who, "what it finds"), db.import(owner, import))
        .await?;
    let start = StartImport {
        parent: filled.pages.team.top(),
        tags: Vec::new(),
        unlinked_attachments: UnlinkedChoice::Append,
        earlier_folder: Some(EarlierFolderChoice::GoOn),
    };
    round
        .ask(
            (who, "its beginning"),
            db.start_import(owner, import, &start),
        )
        .await?;
    // Another one can run now.
    let over = "UPDATE imports SET status = 'cancelled', made = 0, finished_at = now() WHERE id = $1::uuid";
    filled.test_db.run(over, &[&id]).await?;
    Ok(())
}

/// Eight hundred notes of a folder, each with a file, some of which no note shows, in the import and in an earlier one that has made all
/// pages. One file is new.
const NOTES: &str = "WITH folder AS (
       UPDATE imports SET report = jsonb_set(report, '{source}', '\"obsidian\"') WHERE id = $1::uuid
       RETURNING workspace_id, id, report, created_by
     ), earlier AS (
       INSERT INTO imports (workspace_id, id, status, file_name, report, created_by, ready_at, finished_at, root_page_id, choices, outcome)
       SELECT workspace_id, uuidv7(interval '-1 day'), 'done', 'folder.zip', report, created_by, now(), now(), (SELECT root FROM here),
              '{\"tags\": [], \"unlinked_attachments\": \"append\"}',
              '{\"imported\": 0, \"existing\": 0, \"skipped\": 0, \"failed\": 0, \"warnings\": []}'
         FROM folder RETURNING workspace_id, id
     ), the_two AS (
       SELECT workspace_id, id, 'imported' AS state, 0 AS more FROM earlier
       UNION ALL SELECT workspace_id, id, 'pending', 1 FROM folder
     )
     INSERT INTO import_items (workspace_id, import_id, ordinal, source_id, source_sum, title, note_type, state, page_id, is_read,
                               attachments, unlinked)
     SELECT b.workspace_id, b.id, 100 + s.n, '/' || s.n || '.md', (s.n::bigint << 32) + 9, '', 'note', b.state,
            CASE b.state WHEN 'imported' THEN s.id ELSE uuidv7() END, TRUE,
            jsonb_build_array(jsonb_build_array('/' || s.n || '.pdf', 9 + CASE s.n WHEN 7 THEN b.more ELSE 0 END)),
            CASE WHEN s.n <= 100 THEN ARRAY['/' || s.n || '.pdf'] ELSE '{}' END
       FROM the_two b, sheet s WHERE s.n <= 800";

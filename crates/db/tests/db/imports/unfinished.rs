//! Imports that end before all pages are there, and are done again. The pages that are there name some that are not.

use anyhow::{Result, bail};
use zettel_api::{
    ImportId, ImportItemState, ImportOutcome, ImportProblem, ImportStatus, ImportWarning, PageId,
    PartOf,
};
use zettel_db::imports::{NewItem, Progress};
use zettel_test_support::fixtures::Actor;

use super::support::{Stage, note};

/// Every page id in a text for which there is no page.
const LEAD_NOWHERE: &str = "
    SELECT DISTINCT it #>> '{}' FROM page_projection p, jsonb_path_query(p.blocks, '$.**.page_id') AS it
     WHERE NOT EXISTS (SELECT 1 FROM pages g WHERE g.id = (it #>> '{}')::uuid)";

/// Those that no report has either.
const IN_NO_REPORT: &str = "
    SELECT DISTINCT it #>> '{}' FROM page_projection p, jsonb_path_query(p.blocks, '$.**.page_id') AS it
     WHERE NOT EXISTS (SELECT 1 FROM pages g WHERE g.id = (it #>> '{}')::uuid)
       AND NOT EXISTS (SELECT 1 FROM import_items n WHERE n.page_id = (it #>> '{}')::uuid)";

/// Links between two pages that are there, and that nobody finds from the other side.
const WITHOUT_BACKLINK: &str = "
    SELECT p.page_id::text || ' to ' || (it #>> '{}')
      FROM page_projection p, jsonb_path_query(p.blocks, '$.**.page_id') AS it
      JOIN pages g ON g.id = (it #>> '{}')::uuid
     WHERE NOT EXISTS (SELECT 1 FROM page_link l
                        WHERE l.source_page_id = p.page_id AND l.target_page_id = g.id)";

fn six() -> [NewItem; 6] {
    [
        note(0, "root", None),
        note(1, "a", Some(0)),
        note(2, "b", Some(1)),
        note(3, "c", Some(1)),
        note(4, "d", Some(0)),
        note(5, "e", None),
    ]
}

#[derive(Debug, Clone, Copy)]
enum End {
    Cancelled,
    NoRoom,
}

/// Starts an import, makes so many pages, each of which names all others, and ends it.
async fn part(stage: &Stage, who: &Actor, most: usize, end: End) -> Result<ImportId> {
    let items = six();
    let import = stage.ready(who, &items).await?;
    let (job, root) = stage.started(who, import).await?;
    stage.make_pending(&job, root, &items, most).await?;
    match end {
        End::Cancelled => {
            let scope = stage.scope(who).await?;
            stage.db.cancel_import(&scope, import).await?;
        }
        End::NoRoom => {
            let failed = stage.db.fail_import(&job, ImportProblem::NoRoom).await?;
            assert_eq!(failed, Progress::Stored);
        }
    }
    stage.settle_links().await?;
    Ok(import)
}

async fn nothing(stage: &Stage, sql: &'static str, when: &str) -> Result<()> {
    let found = stage.texts(sql).await?;
    assert!(found.is_empty(), "{when}: {found:?}");
    Ok(())
}

#[tokio::test]
async fn wherever_an_import_ends_the_next_one_makes_the_pages_that_its_own_name() -> Result<()> {
    for end in [End::Cancelled, End::NoRoom] {
        // In one step and in two, the second of which adds nothing or something.
        for (first, second) in [(1, 0), (1, 2), (3, 1), (5, 0), (2, 3)] {
            let when = format!("{end:?} after {first}, and after {second} more");
            let stage = Stage::new().await?;
            let member = &stage.world.a.member;
            for most in [first, second] {
                part(&stage, member, most, end).await?;
                nothing(&stage, IN_NO_REPORT, &when).await?;
                nothing(&stage, WITHOUT_BACKLINK, &when).await?;
            }
            let last = stage.ready(member, &six()).await?;
            stage.run(member, last, &six()).await?;
            stage.settle_links().await?;
            nothing(&stage, LEAD_NOWHERE, &when).await?;
            nothing(&stage, WITHOUT_BACKLINK, &when).await?;
            assert_eq!(stage.imported().await?.len(), 6, "{when}");
            // And once more, for nothing.
            let again = stage.ready(member, &six()).await?;
            stage.run(member, again, &six()).await?;
            let ImportStatus::Done { outcome, .. } = stage.import(member, again).await?.status
            else {
                bail!("{when}: it is not done");
            };
            assert_eq!((outcome.imported, outcome.existing), (0, 6), "{when}");
            stage.end().await?;
        }
    }
    Ok(())
}

/// Otherwise they would find out that somebody else has begun with the same notes.
#[tokio::test]
async fn nobody_else_gets_the_ids_of_an_unfinished_import() -> Result<()> {
    let stage = Stage::new().await?;
    let (member, admin) = (&stage.world.a.member, &stage.world.a.admin);
    let first = part(&stage, member, 0, End::Cancelled).await?;
    let pages = async |who, import| {
        let scope = stage.scope(who).await?;
        let items = stage
            .db
            .import_items(&scope, import, (None, None), PartOf::default());
        let made = items
            .await?
            .items
            .into_iter()
            .filter_map(|it| match it.state {
                ImportItemState::Imported { page_id } => Some(page_id),
                ImportItemState::Pending
                | ImportItemState::Existing { .. }
                | ImportItemState::Skipped { .. }
                | ImportItemState::Failed { .. }
                | ImportItemState::Clone { .. } => None,
            });
        anyhow::Ok(made.collect::<Vec<PageId>>())
    };
    let promised = "SELECT page_id::text FROM import_items ORDER BY ordinal";
    let promised = stage.texts(promised).await?;
    let taken_over = |pages: &[PageId]| {
        let mut taken = pages
            .iter()
            .filter(|it| promised.contains(&it.0.to_string()));
        taken.next().is_some()
    };
    let theirs = stage.ready(admin, &six()).await?;
    stage.run(admin, theirs, &six()).await?;
    assert!(!taken_over(&pages(admin, theirs).await?));
    // The member can edit what the admin has made in the team's space, so nothing is left for them.
    let hide = "UPDATE pages SET trashed_at = now(), trash_root_id = id";
    stage.test_db.run(hide, &[]).await?;
    let restore =
        "UPDATE pages SET trashed_at = NULL, trash_root_id = NULL WHERE created_by <> $1::uuid
                      OR created_by IS NULL";
    stage
        .test_db
        .run(restore, &[&admin.id.0.to_string()])
        .await?;
    let own = stage.ready(member, &six()).await?;
    stage.run(member, own, &six()).await?;
    assert!(taken_over(&pages(member, own).await?));
    assert_ne!(first, own);
    stage.end().await
}

/// Every Trilium has a note with the id `root`. Two collections that have nothing else in common are not one.
#[tokio::test]
async fn the_root_of_another_collection_keeps_its_id() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    part(&stage, member, 0, End::Cancelled).await?;
    let promised = "SELECT page_id::text FROM import_items WHERE source_id = 'root'";
    let before = stage.texts(promised).await?;
    let other = [note(0, "root", None), note(1, "z", Some(0))];
    let import = stage.ready(member, &other).await?;
    stage.run(member, import, &other).await?;
    let made = stage.texts("SELECT id::text FROM pages").await?;
    assert!(!made.contains(&before[0]), "{before:?}");
    stage.end().await
}

async fn outcome(stage: &Stage, who: &Actor, import: ImportId) -> Result<ImportOutcome> {
    let ImportStatus::Done { outcome, .. } = stage.import(who, import).await?.status else {
        bail!("it is not done");
    };
    Ok(outcome)
}

/// The importer has left, or somebody else was quicker. The pages that are there name those that the second one makes.
#[tokio::test]
async fn whoever_finishes_the_import_of_somebody_else_finishes_its_links() -> Result<()> {
    for leaves in [true, false] {
        let stage = Stage::new().await?;
        let (member, admin) = (&stage.world.a.member, &stage.world.a.admin);
        part(&stage, member, 2, End::Cancelled).await?;
        if leaves {
            let leave = "DELETE FROM memberships WHERE user_id = $1::uuid";
            let member = member.id.0.to_string();
            stage.test_db.run(leave, &[&member]).await?;
        }
        let theirs = stage.ready(admin, &six()).await?;
        stage.run(admin, theirs, &six()).await?;
        stage.settle_links().await?;
        nothing(&stage, LEAD_NOWHERE, "in the end").await?;
        nothing(&stage, WITHOUT_BACKLINK, "in the end").await?;
        let outcome = outcome(&stage, admin, theirs).await?;
        assert_eq!((outcome.existing, outcome.imported), (2, 4));
        assert_eq!(outcome.warnings, []);
        stage.end().await?;
    }
    Ok(())
}

/// Each of the two pages that were there names four that the member does not get to see.
#[tokio::test]
async fn links_that_nobody_can_finish_are_counted() -> Result<()> {
    // As if two had promised each note a page of its own, and as if the others had put theirs out of sight.
    let another_id = "UPDATE import_items SET page_id = uuidv7() WHERE state = 'pending'";
    let hide = "UPDATE pages SET space_id = $1::uuid, access_list_id = $2::uuid, parent_id = NULL,
                       position = 'a' || id::text
                 WHERE title IN ('Title of b', 'Title of c', 'Title of d', 'Title of e')";
    for is_hidden in [false, true] {
        let stage = Stage::new().await?;
        let (member, admin) = (&stage.world.a.member, &stage.world.a.admin);
        part(&stage, member, 2, End::Cancelled).await?;
        if is_hidden {
            let theirs = stage.ready(admin, &six()).await?;
            stage.run(admin, theirs, &six()).await?;
            stage.settle_links().await?;
            let closed = stage.pages.closed;
            let closed = [closed.id.0, closed.list.0].map(|id| id.to_string());
            let [space, list] = &closed;
            assert_eq!(stage.test_db.run(hide, &[space, list]).await?, 4);
        } else {
            stage.test_db.run(another_id, &[]).await?;
        }
        let last = stage.ready(member, &six()).await?;
        stage.run(member, last, &six()).await?;
        let outcome = outcome(&stage, member, last).await?;
        assert_eq!((outcome.existing, outcome.imported), (2, 4), "{is_hidden}");
        let told = outcome.warnings.iter();
        let told: Vec<_> = told.map(|it| (it.warning, it.count, it.notes)).collect();
        assert_eq!(told, [(ImportWarning::LinkUnresolved, 8, 2)], "{is_hidden}");
        stage.end().await?;
    }
    Ok(())
}

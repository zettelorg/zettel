//! What one person's import is to others.

use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use zettel_api::{ApiErrorCode, ImportItems, ImportStatus, ImportedNote, WorkspaceEvent};
use zettel_e2e::{Person, Stage, refused, until};
use zettel_test_support::trilium::{everything, export, picture};

use super::{done, gate, notes, ready, start, start_with, status, upload};
use crate::command_line::{json, sign_in};

/// The admin imports where only they can look, and then the member imports the same.
#[tokio::test]
async fn a_second_person_gets_pages_of_their_own_and_hears_nothing_of_the_first() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let (admin, member) = (stage.member(&a.admin)?, stage.member(&a.member)?);
    let mut socket = member.listen().await?;
    let first = upload(&admin, everything()?).await?;
    ready(&admin, first).await?;
    // This one has no label that is a tag, which everybody would hear of.
    let hidden = start_with(&admin, first, stage.pages.closed.top(), Vec::new()).await?;
    done(&admin, first).await?;
    // The next thing that they hear of is this.
    let page = admin.write_page(stage.pages.team.top(), "For all").await?;
    let event = WorkspaceEvent::PagesChanged {
        page_ids: vec![page],
    };
    socket.hears(event).await?;
    assert_eq!(
        refused(status(&member, first).await)?,
        ApiErrorCode::NotFound
    );
    let before = member.titles().await?;
    ensure!(!before.contains(&"Kitchen".to_owned()), "{before:?}");

    let second = upload(&member, everything()?).await?;
    ready(&member, second).await?;
    let own = start_with(&member, second, stage.pages.private.top(), Vec::new()).await?;
    done(&member, second).await?;
    let ImportStatus::Done { outcome, .. } = status(&member, second).await? else {
        bail!("it is not done");
    };
    assert_eq!(outcome.existing, 0);
    let theirs = picture(&stage.db, hidden).await?;
    assert_eq!(picture(&stage.db, own).await?, theirs);

    // Whoever has made it reads at a shell what was lost in which note, also in the table for people.
    let about = |items: &ImportItems| {
        let shown = items.items.iter().filter_map(|item| match &item.note {
            ImportedNote::Shown { details, .. } => Some(details.len()),
            ImportedNote::Private => None,
        });
        shown.sum::<usize>()
    };
    let shell = sign_in(&stage.server, &a.member.email, &a.slug).await?;
    let list = format!("imports list-items {} --warning link_removed", second.0);
    let items: ImportItems = json(&shell, &list).await?;
    ensure!(about(&items) > 0, "{items:?}");
    let table = shell.run(&list).await?;
    ensure!(table.printed().contains("javascript:"), "{table:?}");

    // The admin sees that there was one, and not what is in it.
    let items: ImportItems = admin.call("list_import_items", &[&second]).get().await?;
    ensure!(!items.items.is_empty());
    ensure!(
        items
            .items
            .iter()
            .all(|item| item.note == ImportedNote::Private)
    );
    stage.end().await
}

/// The import ends with it wherever it is, nobody hears of a failure, and the next one in another workspace is done.
#[tokio::test]
async fn an_import_ends_with_its_workspace() -> Result<()> {
    for place in Place::ALL {
        end_with_its_workspace(place)
            .await
            .with_context(|| format!("{place:?}"))?;
    }
    Ok(())
}

/// Where an import is when its workspace is deleted.
#[derive(Debug, Clone, Copy)]
enum Place {
    InTheAnalysis,
    BetweenPages,
}

impl Place {
    const ALL: [Self; 2] = [Self::InTheAnalysis, Self::BetweenPages];
}

async fn end_with_its_workspace(place: Place) -> Result<()> {
    let stage = Stage::new().await?;
    let (a, b) = (&stage.world.a, &stage.world.b);
    let (owner, member) = (stage.member(&a.owner)?, stage.member(&a.member)?);
    gate::install(&stage).await?;
    let import = match place {
        Place::InTheAnalysis => {
            gate::close(&stage, "import_items INSERT", 1).await?;
            let import = upload(&owner, export(&notes(1_500))?).await?;
            // It waits for its turn.
            upload(&member, export(&notes(3))?).await?;
            import
        }
        Place::BetweenPages => {
            let import = upload(&owner, export(&notes(300))?).await?;
            ready(&owner, import).await?;
            let waits = upload(&member, export(&notes(3))?).await?;
            ready(&member, waits).await?;
            // Before the statement that is held up, there are 75 pages.
            gate::close(&stage, "import_items UPDATE", 3).await?;
            start(&owner, import, stage.pages.team.top()).await?;
            import
        }
    };
    gate::is_reached(&stage).await?;
    let elsewhere = Person::signed_in(stage.server.url(), &b.owner)?.member_of(b.id);
    let next = upload(&elsewhere, export(&notes(3))?).await?;
    let delete = async {
        let delete = owner.call("delete_workspace", &[]);
        delete.query("confirm", &a.slug).done().await
    };
    // Whoever deletes waits for the step that is under way.
    let go_on = async {
        match place {
            // There it waits for a lock of the database.
            Place::InTheAnalysis => stage.db.until_waiting(1).await?,
            // Here it waits for its turn inside the server, which nobody sees from outside.
            Place::BetweenPages => tokio::time::sleep(Duration::from_millis(200)).await,
        }
        gate::open(&stage).await
    };
    let (deleted, gone_on) = tokio::join!(delete, go_on);
    gone_on?;
    deleted?;
    assert_eq!(
        refused(status(&owner, import).await)?,
        ApiErrorCode::NotFound
    );
    ready(&elsewhere, next).await?;
    until("everything of it is gone", async || {
        let left = "SELECT id::text FROM workspaces WHERE deleted_at IS NOT NULL
                    UNION ALL SELECT id::text FROM pages WHERE title LIKE 'Note %'
                    UNION ALL SELECT id::text FROM imports WHERE workspace_id = $1::uuid
                    UNION ALL SELECT id::text FROM blobs WHERE workspace_id = $1::uuid
                    UNION ALL SELECT blob_id::text FROM blob_chunks WHERE workspace_id = $1::uuid";
        let left = stage.db.texts(left, &[&a.id.0.to_string()]).await?;
        Ok(left.is_empty())
    })
    .await?;
    let log = stage.server.log();
    ensure!(!log.contains("ERROR"), "{log}");
    ensure!(!log.contains("Note "), "the log has a title");
    stage.end().await
}

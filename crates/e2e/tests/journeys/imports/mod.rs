//! Somebody brings their notes along from Trilium, or from another workspace, and all kinds of things happen meanwhile.
//!
//! The measure is an import that nobody disturbed, of the same export: another one has to come to the same
//! pages, whatever happened to it.

mod beside;
mod breaks;
mod folder;
pub(crate) mod gate;
mod killed;
mod measure;
mod moving;
mod notion;
mod people;

use anyhow::{Context as _, Result, bail, ensure};
use zettel_api::{
    Import, ImportId, ImportStatus, PageId, ParentRef, StartImport, TagName, UnlinkedChoice,
};
use zettel_e2e::{CallError, Member, Stage, typed, until};
use zettel_test_support::fixtures::{PageWorld, TestSpace};
use zettel_test_support::trilium::{TriliumNote, picture};

/// So many notes, each with a file, a label, a link to the next one, and one to the last.
fn notes(count: usize) -> Vec<TriliumNote> {
    let id = |number: usize| format!("note{number:08}");
    let note = |number: usize| {
        let (next, last) = (id((number + 1) % count), id(count - 1));
        let html = format!(
            "<h2>Number {number}</h2><p><a href=\"{{note:{next}}}\">next</a>, \
             <a href=\"{{note:{last}}}\">last</a></p><p><img src=\"{{file:file{number:08}}}\"></p>"
        );
        // Every other one is the same picture.
        let bytes = format!(
            "\u{89}picture {}",
            if number.is_multiple_of(2) { 0 } else { number }
        );
        TriliumNote::text(&id(number), &format!("Note {number}"), &html)
            .label("travel")
            .attach(
                &format!("file{number:08}"),
                "picture.png",
                "image",
                bytes.as_bytes(),
            )
    };
    // In folders of ten.
    let mut folders = Vec::new();
    for first in (0..count).step_by(10) {
        let below = (first + 1..count.min(first + 10)).map(note);
        folders.push(note(first).children(below));
    }
    folders
}

async fn upload(who: &Member, zip: Vec<u8>) -> Result<ImportId, CallError> {
    let upload = who.call("upload_import", &[]).query("name", "notes.zip");
    Ok(upload.file(zip).get::<Import>().await?.id)
}

async fn status(who: &Member, import: ImportId) -> Result<ImportStatus, CallError> {
    let import: Import = who.call("get_import", &[&import]).get().await?;
    Ok(import.status)
}

/// Waits until it has been analysed.
async fn ready(who: &Member, import: ImportId) -> Result<()> {
    until("the import is ready", async || {
        match status(who, import).await? {
            ImportStatus::Ready { .. } => Ok(true),
            ImportStatus::Uploading | ImportStatus::Analysing => Ok(false),
            other @ (ImportStatus::Running { .. }
            | ImportStatus::Done { .. }
            | ImportStatus::Failed { .. }
            | ImportStatus::Cancelled { .. }) => bail!("{other:?}"),
        }
    })
    .await
}

/// Starts it, with the label as a tag. Returns the page that everything goes under.
async fn start(who: &Member, import: ImportId, parent: ParentRef) -> Result<PageId> {
    let travel: TagName = typed("travel")?;
    start_with(who, import, parent, vec![travel]).await
}

async fn start_with(
    who: &Member,
    import: ImportId,
    parent: ParentRef,
    tags: Vec<TagName>,
) -> Result<PageId> {
    let start = StartImport {
        parent,
        tags,
        unlinked_attachments: UnlinkedChoice::Append,
        earlier_folder: None,
    };
    let start = who.call("start_import", &[&import]).body(&start);
    let started: Import = start.get().await?;
    let ImportStatus::Running { root_page_id, .. } = started.status else {
        bail!("{started:?}");
    };
    Ok(root_page_id)
}

/// Waits for its end, also while the database is away, and for as long as it gets on: how long all of it takes says
/// more about the machine than about the import. The runner has a limit for the whole test.
async fn done(who: &Member, import: ImportId) -> Result<()> {
    let (mut pages, mut is_done) = (None, false);
    while !is_done {
        until("the import has more pages, or is done", async || {
            match status(who, import).await {
                Ok(ImportStatus::Done { .. }) => is_done = true,
                Ok(ImportStatus::Running { done, .. }) if pages != Some(done) => pages = Some(done),
                Ok(ImportStatus::Running { .. }) | Err(CallError::Refused(_)) => return Ok(false),
                other => bail!("{other:?}"),
            }
            Ok(true)
        })
        .await
        .with_context(|| format!("it had {pages:?} pages"))?;
    }
    Ok(())
}

/// A second workspace on the stage, with an import that nobody disturbs.
struct Measure {
    picture: Vec<String>,
}

impl Measure {
    async fn new(stage: &Stage, zip: Vec<u8>) -> Result<Self> {
        let b = &stage.world.b;
        let space: TestSpace = PageWorld::create(&stage.db, b).await?.team;
        let owner = stage.server.url();
        let owner = zettel_e2e::Person::signed_in(owner, &b.owner)?.member_of(b.id);
        let import = upload(&owner, zip).await?;
        ready(&owner, import).await?;
        let root = start(&owner, import, space.top()).await?;
        done(&owner, import).await?;
        Ok(Self {
            picture: picture(&stage.db, root).await?,
        })
    }

    /// Fails unless the import of the first workspace has made the same, and nothing else.
    async fn compare(&self, stage: &Stage, root: PageId) -> Result<()> {
        let found = picture(&stage.db, root).await?;
        for (found, expected) in found.iter().zip(&self.picture) {
            ensure!(found == expected, "{found}\ninstead of\n{expected}");
        }
        ensure!(found.len() == self.picture.len(), "{} lines", found.len());
        // The same room is taken, and nothing is left of what was in the way.
        let storage = "SELECT DISTINCT charged_bytes::text FROM workspace_storage";
        let storage = stage.db.texts(storage, &[]).await?;
        ensure!(
            storage.len() == 1,
            "the workspaces are not as full: {storage:?}"
        );
        let others = "SELECT id::text FROM blobs WHERE state <> 'ready'";
        let others = stage.db.texts(others, &[]).await?;
        ensure!(others.is_empty(), "blobs are left");
        let twice = "SELECT title FROM pages WHERE title LIKE 'Note %' GROUP BY title, workspace_id
                      HAVING count(*) > 1";
        let twice = stage.db.texts(twice, &[]).await?;
        ensure!(twice.is_empty(), "there twice: {twice:?}");
        Ok(())
    }
}

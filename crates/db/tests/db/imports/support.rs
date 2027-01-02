//! An import, step by step, without anything that reads an archive.

use std::convert::Infallible;

use anyhow::{Context as _, Result};
use bytes::Bytes;
use futures_util::stream;
use sha2::{Digest as _, Sha256};
use zettel_api::{
    Block, BlockContent, FileId, FileName, Import, ImportId, ImportReport, ImportSource,
    ImportStatus, ItemOrdinal, PageId, PageTitle, ParentRef, ReportedLabels, StartImport,
    TagCandidate, UnlinkedChoice,
};
use zettel_db::body::{FirstBody, PageContent, ServerLock, Writer, start};
use zettel_db::files::{CHUNK_BYTES, Incoming, Sha256Hash, Stored};
use zettel_db::imports::{
    ImportJob, ImportStage, ImportedFile, ImportedPage, ImportedProperties, NewItem, NewItemState,
    PageOutcome, PageText, Progress, ReadNote,
};
use zettel_db::{Db, DbError, Scope};
use zettel_doc::blocks::{links, seed};
use zettel_doc::media::sniff;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, World, paragraph};

use crate::support::scope;

/// A server that may write, with people and pages in its first workspace.
pub(super) struct Stage {
    pub(super) test_db: TestDb,
    pub(super) world: World,
    pub(super) pages: PageWorld,
    pub(super) db: Db,
    pub(super) writer: Writer,
    /// As long as nobody else takes it, this is the server.
    pub(super) lock: ServerLock,
}

pub(super) fn stored(bytes: &[u8]) -> Stored {
    Stored {
        size: bytes.len() as u64,
        sha256: Sha256Hash(Sha256::digest(bytes).into()),
        media: sniff(bytes),
    }
}

pub(super) async fn put(incoming: &Incoming, bytes: &[u8]) -> Result<Stored> {
    let pieces: Vec<Result<Bytes, Infallible>> = bytes
        .chunks(CHUNK_BYTES)
        .map(|piece| Ok(Bytes::copy_from_slice(piece)))
        .collect();
    let blob = incoming.blob();
    blob.store().put(blob, stream::iter(pieces)).await?;
    Ok(stored(bytes))
}

/// A note that becomes a page, below another one.
pub(super) fn note(ordinal: u32, id: &str, parent: Option<u32>) -> NewItem {
    NewItem {
        ordinal: ItemOrdinal(ordinal),
        source_id: id.to_owned(),
        source_sum: None,
        title: format!("Title of {id}"),
        note_type: "text".to_owned(),
        parent: parent.map(ItemOrdinal),
        state: NewItemState::Pending {
            page: PageId::generate(),
            attachments: Vec::new(),
        },
        warnings: Vec::new(),
        raw: Some("{\"type\": \"text\"}".to_owned()),
    }
}

/// What is found in a note that has nothing special.
pub(super) fn read_note(item: &NewItem) -> ReadNote {
    ReadNote {
        ordinal: item.ordinal,
        is_hopeless: false,
        files: Vec::new(),
        shows: Vec::new(),
        copies: Vec::new(),
        warnings: item.warnings.clone(),
        details: Vec::new(),
        needs: Vec::new(),
    }
}

/// With files of these sizes on its page, and attachments that no page shows.
pub(super) fn with_files(
    mut item: NewItem,
    sizes: &[u64],
    others: &[(&str, u64)],
) -> (NewItem, ReadNote) {
    if let NewItemState::Pending { attachments, .. } = &mut item.state {
        let others = others.iter().map(|(id, size)| ((*id).to_owned(), *size));
        *attachments = others.collect();
    }
    let read = ReadNote {
        files: sizes.to_vec(),
        ..read_note(&item)
    };
    (item, read)
}

pub(super) fn report(labels: &[&str]) -> Result<ImportReport> {
    let tags = labels.iter().map(|label| {
        Ok(TagCandidate {
            name: (*label).to_owned().try_into()?,
            pages: 1,
            color: None,
        })
    });
    Ok(ImportReport {
        source: ImportSource::Trilium,
        notes_in_export: 1,
        importable: 1,
        skipped: 0,
        skipped_by: Vec::new(),
        clones: 0,
        files: 0,
        unlinked_attachments: 0,
        copied_attachments: 0,
        unresolved_links: 0,
        kept_attributes: 0,
        record_mib: 0,
        by_type: Vec::new(),
        labels: ReportedLabels::Shown {
            tags: tags.collect::<Result<_>>()?,
        },
        warnings: Vec::new(),
    })
}

pub(super) fn into(parent: ParentRef) -> StartImport {
    StartImport {
        parent,
        tags: Vec::new(),
        unlinked_attachments: UnlinkedChoice::Leave,
        earlier_folder: None,
    }
}

/// A page with these blocks.
pub(super) fn text(page: PageId, title: &str, blocks: Vec<Block>) -> Result<PageText> {
    let links = links(&blocks).pages.into_iter().collect();
    let snapshot = seed(&blocks)?;
    Ok(PageText {
        page,
        title: PageTitle::nearest(title),
        icon: None,
        other_names: Vec::new(),
        times: None,
        links,
        body: FirstBody::new(snapshot, &PageContent::new(blocks))?,
        files: Vec::new(),
        threads: Vec::new(),
    })
}

/// The page of an item of the list, below these.
pub(super) fn page_of(item: &NewItem, above: &[PageId]) -> Result<ImportedPage> {
    page_with(item, above, vec![paragraph(&item.title)])
}

pub(super) fn page_with(
    item: &NewItem,
    above: &[PageId],
    blocks: Vec<Block>,
) -> Result<ImportedPage> {
    let NewItemState::Pending { page, .. } = &item.state else {
        anyhow::bail!("{item:?} becomes no page");
    };
    Ok(ImportedPage {
        ordinal: item.ordinal,
        above: above.to_vec(),
        text: text(*page, &item.title, blocks)?,
        goes_on: Vec::new(),
        tags: Vec::new(),
        properties: ImportedProperties::default(),
        outcome: PageOutcome::Imported,
        warnings: Vec::new(),
    })
}

pub(super) fn file(name: &str, incoming: Incoming, stored: Stored) -> Result<ImportedFile> {
    Ok(ImportedFile {
        id: FileId::generate(),
        name: FileName::try_from(name.to_owned())?,
        incoming,
        stored,
    })
}

impl Stage {
    pub(super) async fn new() -> Result<Self> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let started = start(&test_db.url()).await?;
        Ok(Self {
            test_db,
            world,
            pages,
            db: started.db,
            writer: started.writer,
            lock: started.lock,
        })
    }

    /// The next server, after the one before was killed.
    pub(super) async fn restarted(self) -> Result<Self> {
        self.db.close().await;
        drop(self.lock);
        let started = start(&self.test_db.url()).await?;
        Ok(Self {
            test_db: self.test_db,
            world: self.world,
            pages: self.pages,
            db: started.db,
            writer: started.writer,
            lock: started.lock,
        })
    }

    pub(super) async fn end(self) -> Result<()> {
        self.db.close().await;
        drop(self.lock);
        self.test_db.close().await
    }

    pub(super) async fn scope(&self, who: &Actor) -> Result<Scope> {
        scope(&self.db, who, self.world.a.id).await
    }

    pub(super) async fn upload(&self, who: &Actor) -> Result<Import> {
        let scope = self.scope(who).await?;
        let name = FileName::try_from("notes.zip".to_owned())?;
        let bytes = b"PK archive";
        let upload = self.db.begin_import(&scope, &name, 10).await?;
        let blob = upload.blob();
        let pieces = [Ok::<_, Infallible>(Bytes::from_static(bytes))];
        blob.store().put(blob, stream::iter(pieces)).await?;
        let import = self.db.finish_import_upload(&scope, upload, stored(bytes));
        Ok(import.await?)
    }

    pub(super) async fn job(&self) -> Result<ImportJob> {
        let job = self.db.claim_import(&self.writer).await?;
        job.context("there is nothing to do")
    }

    /// An import of this person that has these notes and waits to be started.
    pub(super) async fn ready(&self, who: &Actor, items: &[NewItem]) -> Result<ImportId> {
        self.ready_with(who, items, &[]).await
    }

    pub(super) async fn ready_with(
        &self,
        who: &Actor,
        items: &[NewItem],
        labels: &[&str],
    ) -> Result<ImportId> {
        let pending = |item: &&NewItem| matches!(item.state, NewItemState::Pending { .. });
        let read: Vec<_> = items.iter().filter(pending).map(read_note).collect();
        self.ready_from(who, (items, &read), labels).await
    }

    pub(super) async fn ready_from(
        &self,
        who: &Actor,
        (items, read): (&[NewItem], &[ReadNote]),
        labels: &[&str],
    ) -> Result<ImportId> {
        let import = self.upload(who).await?;
        let job = self.job().await?;
        let stored = self.db.store_import_items(&job, items).await?;
        assert_eq!(stored, Progress::Stored);
        let notes = items.iter();
        let notes = notes.filter(|it| !matches!(it.state, NewItemState::CloneOf(_)));
        let is_folder = items.iter().any(|item| item.source_id.starts_with('/'));
        let report = ImportReport {
            source: match is_folder {
                true => ImportSource::Obsidian,
                false => ImportSource::Trilium,
            },
            notes_in_export: u32::try_from(notes.count())?,
            ..report(labels)?
        };
        let listed = self.db.finish_listing(&job, &report).await?;
        assert_eq!(listed, Progress::Stored);
        let job = self.job().await?;
        let unread = self.db.unread_notes(&job, 1_000).await?;
        assert_eq!(unread.len(), read.len());
        let stored = self.db.store_read_notes(&job, read).await?;
        assert_eq!(stored, Progress::Stored);
        let finished = self.db.finish_analysis(&job).await?;
        assert_eq!(finished, Progress::Stored);
        Ok(import.id)
    }

    /// Starts an import in the space of the team, and returns its root page.
    pub(super) async fn started(
        &self,
        who: &Actor,
        import: ImportId,
    ) -> Result<(ImportJob, PageId)> {
        let start = into(self.pages.team.top());
        let started = self.start(who, import, &start).await??;
        let ImportStatus::Running { root_page_id, .. } = started.status else {
            anyhow::bail!("{started:?}");
        };
        Ok((self.job().await?, root_page_id))
    }

    pub(super) async fn start(
        &self,
        who: &Actor,
        import: ImportId,
        start: &StartImport,
    ) -> Result<Result<Import, DbError>> {
        let scope = self.scope(who).await?;
        Ok(self.db.start_import(&scope, import, start).await)
    }

    /// Runs an import that is ready to its end, all pages at once. Returns its root page.
    pub(super) async fn run(
        &self,
        who: &Actor,
        import: ImportId,
        items: &[NewItem],
    ) -> Result<PageId> {
        let (job, root) = self.started(who, import).await?;
        self.make_pending(&job, root, items, usize::MAX).await?;
        self.end_run(&job).await?;
        Ok(root)
    }

    /// Makes up to `most` pages, all at once, each with a link to every other note.
    pub(super) async fn make_pending(
        &self,
        job: &ImportJob,
        root: PageId,
        items: &[NewItem],
        most: usize,
    ) -> Result<()> {
        let places = self.db.import_places(job).await?.places;
        let pending = self.db.pending_notes(job, 1_000).await?;
        let mut pages = Vec::new();
        for note in pending.iter().take(most) {
            let place_of = |ordinal| places.iter().find(|it| it.ordinal == ordinal);
            let place = place_of(note.ordinal).context("a place")?;
            let first = place.parent.and_then(place_of);
            let parents = std::iter::successors(first, |it| it.parent.and_then(place_of));
            let above: Vec<_> = parents.map(|it| it.page).chain([root]).collect();
            let item = items.iter().find(|item| item.ordinal == note.ordinal);
            let links = places
                .iter()
                .map(|it| Block::new(BlockContent::PageLink { page_id: it.page }));
            let mut page = page_with(item.context("an item")?, &above, links.collect())?;
            page.text.page = place.page;
            pages.push(page);
        }
        let made = self
            .db
            .commit_import_pages(&self.writer, job, &pages)
            .await?;
        assert_eq!(made, Progress::Stored);
        Ok(())
    }

    /// Stores the links that are left, and ends the run.
    pub(super) async fn end_run(&self, job: &ImportJob) -> Result<()> {
        self.link(job).await?;
        assert_eq!(self.db.finish_import(job).await?, Progress::Stored);
        Ok(())
    }

    pub(super) async fn link(&self, job: &ImportJob) -> Result<()> {
        let mut last = None;
        while let Some(linked) = self.db.link_import_pages(job, last).await? {
            last = Some(linked);
        }
        Ok(())
    }

    /// Does what is left to do for imports that are over.
    pub(super) async fn settle_links(&self) -> Result<()> {
        while let Some(job) = self.db.claim_import(&self.writer).await? {
            anyhow::ensure!(matches!(job.stage, ImportStage::Linking { .. }), "{job:?}");
            self.link(&job).await?;
            let _left = self.db.leave_it_at_that(&job).await?;
        }
        Ok(())
    }

    pub(super) async fn import(&self, who: &Actor, import: ImportId) -> Result<Import> {
        let scope = self.scope(who).await?;
        Ok(self.db.import(&scope, import).await?)
    }

    pub(super) async fn texts(&self, sql: &'static str) -> Result<Vec<String>> {
        let rows = self.test_db.texts(sql, &[]).await?;
        Ok(rows.into_iter().flatten().collect())
    }

    /// Every page below the root pages of imports, as `title in title`, in their order.
    pub(super) async fn imported(&self) -> Result<Vec<String>> {
        self.texts(
            "SELECT p.title || ' in ' || above.title FROM pages p JOIN pages above ON above.id = p.parent_id
              WHERE p.id IN (SELECT page_id FROM import_items WHERE state IN ('imported', 'failed'))
              ORDER BY above.title, p.position, p.id",
        )
        .await
    }
}

//! The index of one workspace.

use std::fmt;

use tantivy::indexer::{IndexWriterOptions, LogMergePolicy};
use tantivy::{IndexReader, IndexWriter, ReloadPolicy};
use zettel_api::PageId;

use crate::broken::{Broken, reading, writing};
use crate::columns::Columns;
use crate::files::Files;
use crate::lists::ReadableLists;
use crate::page::{Page, Version};
use crate::people::People;
use crate::readable::Views;
use crate::schema::{Fields, id_term};
use crate::stamp::Stamp;
use crate::view::ReadableView;

/// What a writer keeps in memory before it writes, in bytes. It needs as much once more while it writes.
pub const WRITER_MEMORY: usize = 50_000_000;
/// How much text may wait for a writer, in bytes. It could be ten thousand pages of any length otherwise.
const WAITING_MOST: usize = 32_000_000;
/// The share of a file's pages that may be deleted before it is written anew.
const DELETED_MOST: f32 = 0.3;

/// The index of one workspace. Any number of threads can search it, while one [`Writer`] changes it.
pub struct Index {
    pub(crate) tantivy: tantivy::Index,
    files: Files,
    reader: IndexReader,
    fields: Fields,
    views: Views,
}

/// Changes an index. There is one at a time for each.
///
/// Nobody finds a change before [`Writer::commit`]. Afterwards all are there, also after a crash. A crash
/// before that can leave some of them, but no page in part: compare [`Index::versions`].
///
/// After an error drop it and make another one.
pub struct Writer {
    tantivy: IndexWriter,
    files: Files,
    reader: IndexReader,
    fields: Fields,
    waiting: usize,
}

/// How large an index is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub pages: u64,
    pub bytes: u64,
}

impl Index {
    pub(crate) fn new(
        tantivy: tantivy::Index,
        files: Files,
        fields: Fields,
    ) -> tantivy::Result<Self> {
        let reader = tantivy
            .reader_builder()
            // Nothing is stored, so there is nothing to keep.
            .doc_store_cache_num_blocks(0)
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;
        Ok(Self {
            tantivy,
            files,
            reader,
            fields,
            views: Views::default(),
        })
    }

    /// Fails with [`Broken::NotWritten`] while there is another one.
    pub fn writer(&self) -> Result<Writer, Broken> {
        let writer = writing(|| {
            let options = IndexWriterOptions::builder()
                .memory_budget_per_thread(WRITER_MEMORY)
                .num_worker_threads(1)
                .num_merge_threads(1)
                .build();
            let tantivy: IndexWriter = self.tantivy.writer_with_options(options)?;
            let mut policy = LogMergePolicy::default();
            policy.set_del_docs_ratio_before_merge(DELETED_MOST);
            tantivy.set_merge_policy(Box::new(policy));
            // A commit that was interrupted leaves files whose names the same commit needs again.
            tantivy.garbage_collect_files().wait()?;
            self.files.tidy()?;
            Ok(Writer {
                tantivy,
                files: self.files.clone(),
                reader: self.reader.clone(),
                fields: self.fields,
                waiting: 0,
            })
        });
        self.files.whole()?;
        writer
    }

    /// The index as somebody may see it who can read the pages in `lists`, as of the last commit.
    /// `people` are the members whose names a query can say.
    pub fn view(&self, lists: &ReadableLists, people: People) -> Result<ReadableView, Broken> {
        self.files.whole()?;
        reading(|| {
            let segments = self
                .views
                .get(&self.reader.searcher(), lists, &self.fields)?;
            Ok(ReadableView::new(segments, self.fields, people))
        })
    }

    /// Every page with the version that the index has of it, in no order.
    pub fn versions(&self) -> Result<Vec<(PageId, Version)>, Broken> {
        self.files.whole()?;
        reading(|| {
            let searcher = self.reader.searcher();
            let mut versions = Vec::new();
            for segment in searcher.segment_readers() {
                let columns = Columns::open(segment)?;
                let pages = segment.doc_ids_alive();
                versions.extend(pages.map(|doc| (columns.page(doc), columns.version(doc))));
            }
            Ok(versions)
        })
    }

    pub fn size(&self) -> Result<Size, Broken> {
        reading(|| {
            let searcher = self.reader.searcher();
            let bytes = searcher.space_usage()?.total().get_bytes();
            Ok(Size {
                pages: searcher.num_docs(),
                bytes,
            })
        })
    }
}

impl Writer {
    /// Adds a page, or replaces what the index has of it.
    pub fn put(&mut self, page: &Page<'_>) -> Result<(), Broken> {
        self.files.whole()?;
        let texts = page.body.iter().map(|block| block.text.len());
        self.waiting += page.title.len() + texts.sum::<usize>();
        writing(|| {
            self.tantivy
                .delete_term(id_term(self.fields.page, page.id.0));
            self.tantivy.add_document(self.fields.document(page))?;
            if self.waiting > WAITING_MOST {
                self.store()?;
            }
            Ok(())
        })
    }

    pub fn remove(&mut self, page: PageId) -> Result<(), Broken> {
        writing(|| {
            self.tantivy.delete_term(id_term(self.fields.page, page.0));
            Ok(())
        })
    }

    /// Stores all changes. Every view that is made from now on has them.
    ///
    /// Files are joined in the background. If one of them is found to be damaged there, the next commit says
    /// so, or whoever searches next.
    pub fn commit(&mut self) -> Result<(), Broken> {
        let stored = writing(|| self.store());
        self.files.whole()?;
        stored?;
        reading(|| self.reader.reload())
    }

    /// Waits until the files are in order. Without it, a writer that is dropped stops where it is, which
    /// does no harm.
    pub fn close(self) -> Result<(), Broken> {
        let Self {
            tantivy,
            files,
            reader,
            ..
        } = self;
        let closed = writing(|| tantivy.wait_merging_threads());
        files.whole()?;
        closed?;
        reading(|| reader.reload())
    }

    fn store(&mut self) -> tantivy::Result<()> {
        let mut commit = self.tantivy.prepare_commit()?;
        commit.set_payload(&Stamp::OURS.written()?);
        commit.commit()?;
        self.waiting = 0;
        Ok(())
    }
}

impl fmt::Debug for Index {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Index").finish_non_exhaustive()
    }
}

impl fmt::Debug for Writer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let waiting = &self.waiting;
        f.debug_struct("Writer")
            .field("waiting", waiting)
            .finish_non_exhaustive()
    }
}

//! The index of one workspace.

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

use tantivy::indexer::{IndexWriterOptions, LogMergePolicy};
use tantivy::{DocId, IndexReader, IndexWriter, ReloadPolicy};
use zettel_api::PageId;

use crate::bounds::Coverage;
use crate::broken::{Broken, reading, writing};
use crate::columns::Columns;
use crate::files::Files;
use crate::lists::ReadableLists;
use crate::page::{Page, Version};
use crate::people::People;
use crate::readable::{Limits, Views};
use crate::schema::{Fields, id_term, number};
use crate::stamp::Stamp;
use crate::view::ReadableView;

/// What a writer keeps in memory before it writes, in bytes. It needs as much once more while it writes.
pub const WRITER_MEMORY: usize = 50_000_000;
/// The share of a file's pages that may be deleted before it is written anew.
const DELETED_MOST: f32 = 0.3;

/// The index of one workspace. Any number of threads can search it, while one [`Writer`] changes it.
pub struct Index {
    pub(crate) tantivy: tantivy::Index,
    files: Files,
    reader: IndexReader,
    fields: Fields,
    pub(crate) views: Arc<Views>,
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
    views: Arc<Views>,
    fields: Fields,
    waiting: usize,
}

/// How large an index is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub pages: u64,
    /// How many of these are only indexed in part, see [`Coverage::InPart`].
    pub in_part: u64,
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
        let views = Views::new(Limits::default());
        views.prepare(&reader.searcher(), &fields)?;
        Ok(Self {
            tantivy,
            files,
            reader,
            fields,
            views: Arc::new(views),
        })
    }

    #[cfg(test)]
    pub(crate) fn with_limits(self, limits: Limits) -> Self {
        let views = Arc::new(Views::new(limits));
        Self { views, ..self }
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
                views: Arc::clone(&self.views),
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
        self.view_without(lists, &HashSet::new(), people)
    }

    /// The same, as if the pages in `without` had been deleted. They are those that moved to another list and
    /// that the index still has in the old one. Without this, their words would count for somebody who can
    /// no longer open them, until the next commit.
    pub fn view_without(
        &self,
        lists: &ReadableLists,
        without: &HashSet<PageId>,
        people: People,
    ) -> Result<ReadableView, Broken> {
        self.files.whole()?;
        reading(|| {
            let searcher = self.reader.searcher();
            let may_see = (lists, without);
            self.views.get(&searcher, may_see, &self.fields, people)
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
            let mut in_part = 0;
            for segment in searcher.segment_readers() {
                let columns = Columns::open(segment)?;
                let is_in_part = |doc: &DocId| columns.coverage(*doc) == Coverage::InPart;
                in_part += number(segment.doc_ids_alive().filter(is_in_part).count());
            }
            Ok(Size {
                pages: searcher.num_docs(),
                in_part,
                bytes,
            })
        })
    }
}

impl Writer {
    /// Adds a page, or replaces what the index has of it.
    /// Says whether all of the page can be found.
    pub fn put(&mut self, page: &Page<'_>) -> Result<Coverage, Broken> {
        self.files.whole()?;
        let texts = page.body.iter().map(|block| block.text.len());
        self.waiting += page.title.len() + texts.sum::<usize>();
        writing(|| {
            self.tantivy
                .delete_term(id_term(self.fields.page, page.id.0));
            let (document, coverage) = self.fields.document(page);
            self.tantivy.add_document(document)?;
            if self.waiting > self.views.limits.waiting {
                self.store()?;
            }
            Ok(coverage)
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
        show(&self.reader, &self.views, &self.fields)
    }

    /// Waits until the files are in order. Without it, a writer that is dropped stops where it is, which
    /// does no harm.
    pub fn close(self) -> Result<(), Broken> {
        let Self {
            tantivy,
            files,
            reader,
            views,
            fields,
            ..
        } = self;
        let closed = writing(|| tantivy.wait_merging_threads());
        files.whole()?;
        closed?;
        show(&reader, &views, &fields)
    }

    fn store(&mut self) -> tantivy::Result<()> {
        let mut commit = self.tantivy.prepare_commit()?;
        commit.set_payload(&Stamp::OURS.written()?);
        commit.commit()?;
        self.waiting = 0;
        Ok(())
    }
}

/// Lets everybody who searches from now on see what is stored.
fn show(reader: &IndexReader, views: &Views, fields: &Fields) -> Result<(), Broken> {
    reading(|| {
        reader.reload()?;
        views.prepare(&reader.searcher(), fields)
    })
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

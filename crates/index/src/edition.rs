//! A page with comments is stored twice: with them, and as if nobody had said anything. Whoever searches sees one of the
//! two, and nothing that is asked of an index has to know of it.

use tantivy::SegmentReader;
use tantivy::schema::{Field, IndexRecordOption};
use tantivy::{DocId, Term};

use crate::bounds::Coverage;
use crate::docs::Docs;
use crate::lists::Comments;
use crate::page::Page;
use crate::segment::each_doc;

/// How often a page is stored at most.
pub const EDITIONS: usize = 2;

/// Which of the two something stored is. A page without comments is stored once, for everybody, and is none of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edition {
    WithComments,
    WithoutComments,
}

impl Edition {
    /// What is stored of a page, each with what it is.
    pub(crate) fn pages<'p>(page: &Page<'p>) -> impl Iterator<Item = (Option<Self>, Page<'p>)> {
        let is_silent = page.comments.is_empty() && page.comments_given == Coverage::Whole;
        let editions: &[Option<Self>] = if is_silent {
            &[None]
        } else {
            &[Some(Self::WithComments), Some(Self::WithoutComments)]
        };
        let page = *page;
        editions.iter().map(move |edition| {
            let page = match edition {
                None | Some(Self::WithComments) => page,
                Some(Self::WithoutComments) => Page {
                    comments: &[],
                    comments_given: Coverage::Whole,
                    ..page
                },
            };
            (*edition, page)
        })
    }

    /// The one that is hidden from somebody.
    pub(crate) const fn hidden_from(comments: Comments) -> Self {
        match comments {
            Comments::Told => Self::WithoutComments,
            Comments::Withheld => Self::WithComments,
        }
    }

    pub(crate) const fn as_bytes(self) -> &'static [u8] {
        match self {
            Self::WithComments => b"with",
            Self::WithoutComments => b"without",
        }
    }

    /// Passes on everything in a segment that is this one, also what is deleted.
    fn each(
        self,
        reader: &SegmentReader,
        field: Field,
        visit: impl FnMut(DocId),
    ) -> tantivy::Result<()> {
        let term = Term::from_field_bytes(field, self.as_bytes());
        let index = reader.inverted_index(field)?;
        if let Some(postings) = index.read_block_postings(&term, IndexRecordOption::Basic)? {
            each_doc(postings, visit);
        }
        Ok(())
    }

    /// Leaves out what is this one.
    pub(crate) fn leave_out(
        self,
        reader: &SegmentReader,
        field: Field,
        docs: &mut Docs,
    ) -> tantivy::Result<()> {
        self.each(reader, field, |doc| docs.remove(doc))
    }

    /// Everything in a segment that is this one.
    pub(crate) fn docs(self, reader: &SegmentReader, field: Field) -> tantivy::Result<Docs> {
        let mut docs = Docs::none(reader.max_doc());
        self.each(reader, field, |doc| docs.insert(doc))?;
        Ok(docs)
    }
}

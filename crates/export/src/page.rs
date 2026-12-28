//! One page with all that is written about it. Markdown, HTML and the file for Zettel are each made of this,
//! and so is whatever a later format needs.

use std::collections::BTreeSet;

use zettel_api::{FileId, LinkHref, LinkTarget, PageId, Tag};
use zettel_doc::markdown::{Names, Places, RelativeAddress};

use crate::sidecar::PageRecord;

/// Where a link in an exported page leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target<'a> {
    /// A page of the archive.
    Page(&'a RelativeAddress),
    /// A file of this page, whose bytes are in the archive.
    File(&'a RelativeAddress),
    /// A file of this page that a browser would run as a page under its own name. It is in the archive under
    /// a name that makes text of it, and nothing shows it as a picture or in a frame: it is only linked to.
    InertFile(&'a RelativeAddress),
    /// A page or a file that is not in the archive. Only Zettel knows where it is.
    Outside,
    /// Somewhere else. It was checked when it was put into the page: the web, a mail address or a telephone number.
    Web(&'a LinkHref),
}

/// A page below another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Below {
    pub title: String,
    pub address: RelativeAddress,
}

/// One page with all that is written about it: what Markdown, HTML and the file for Zettel are each made of.
#[derive(Debug, Clone)]
pub struct PageDoc<'a> {
    pub record: &'a PageRecord,
    /// Its tags, as the reader knows them.
    pub tags: Vec<&'a Tag>,
    /// What the pages and people are called that it names.
    pub names: &'a Names,
    /// Where the pages and files are that it links to, if they are in the archive.
    pub places: &'a Places,
    /// Those of its files whose names were made inert.
    pub inert: BTreeSet<FileId>,
    /// The pages right below it.
    pub below: Vec<Below>,
    /// The way to the tree of all pages, which an export as HTML has.
    pub index: RelativeAddress,
}

impl<'a> PageDoc<'a> {
    #[must_use]
    pub fn page(&self, id: PageId) -> Target<'a> {
        self.places
            .pages
            .get(&id)
            .map_or(Target::Outside, Target::Page)
    }

    #[must_use]
    pub fn file(&self, id: FileId) -> Target<'a> {
        match self.places.files.get(&id) {
            None => Target::Outside,
            Some(address) if self.inert.contains(&id) => Target::InertFile(address),
            Some(address) => Target::File(address),
        }
    }

    /// Where an address in the page leads from the archive.
    #[must_use]
    pub fn target(&self, href: &'a LinkHref) -> Target<'a> {
        match href.target() {
            LinkTarget::Page(id) => self.page(id),
            LinkTarget::File(id) => self.file(id),
            LinkTarget::Web(_) => Target::Web(href),
        }
    }
}

//! The content of a page for a copy of that page.

use std::collections::BTreeMap;

use sha2::{Digest as _, Sha256};
use uuid::Builder;
use zettel_api::{FileId, LinkHref, LinkTarget, Mark, PageId, ViewId};

use super::read::{element_id, mark};
use crate::engine::{AttrValue, Element, MarkName, MarkValue, Marks, Node, TextRun, Tree};
use crate::schema::{MarkKind, NodeKind, attribute};

/// What was copied together, and what each copy is called.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Copies {
    pub pages: BTreeMap<PageId, PageId>,
    /// The files of the one page that is copied. A file of another page is not shown there, and so not in
    /// the copy either: it keeps its id.
    pub files: BTreeMap<FileId, FileId>,
}

/// What the view of a database is called in a copy of that database, or in what an import has made of it. It is made of
/// the two, so that a text which names the view says the same as the database does, and neither has to ask the other.
#[must_use]
pub fn view_in(database: PageId, original: ViewId) -> ViewId {
    let digest = Sha256::new()
        .chain_update(database.0)
        .chain_update(original.0)
        .finalize();
    let bytes = digest.first_chunk().copied().unwrap_or_default();
    ViewId(Builder::from_custom_bytes(bytes).into_uuid())
}

/// What stands on a copy of the page `original`: the same, but links to a page or a file that was copied as
/// well lead to its copy. Comments stay behind, because they belong to the original.
///
/// It goes by the nodes and not by the blocks, so that also those stay that this version does not know.
#[must_use]
pub fn copy_of(original: &Tree, copies: &Copies) -> Tree {
    Tree::from(copies.nodes(&original.children))
}

impl Copies {
    /// Recursion is safe here: no document in an engine nests deeper than its limit.
    fn nodes(&self, nodes: &[Node]) -> Vec<Node> {
        let node = |node: &Node| match node {
            Node::Element(element) => Node::Element(self.element(element)),
            Node::Text(runs) => Node::Text(runs.iter().map(|run| self.run(run)).collect()),
            Node::Foreign => Node::Foreign,
        };
        nodes.iter().map(node).collect()
    }

    fn element(&self, element: &Element) -> Element {
        let mut copy = Element {
            name: element.name.clone(),
            attributes: element.attributes.clone(),
            children: self.nodes(&element.children),
        };
        if let Some((name, id)) = self.new_id(element) {
            copy.attributes.insert(name.to_owned(), id);
        }
        if let Some(view) = self.new_view(element) {
            copy.attributes
                .insert(attribute::VIEW_ID.to_owned(), view.0.to_string().into());
        }
        copy
    }

    /// The attribute that has to change, if the element leads to something that was copied.
    fn new_id(&self, element: &Element) -> Option<(&'static str, AttrValue)> {
        match NodeKind::from_name(&element.name)? {
            NodeKind::PageBlock | NodeKind::DatabaseBlock | NodeKind::PageLink => {
                let page: PageId = element_id(element, attribute::PAGE_ID)?;
                let copy = self.pages.get(&page)?;
                Some((attribute::PAGE_ID, copy.0.to_string().into()))
            }
            NodeKind::Image | NodeKind::File => {
                let file: FileId = element_id(element, attribute::FILE_ID)?;
                let copy = self.files.get(&file)?;
                Some((attribute::FILE_ID, copy.0.to_string().into()))
            }
            NodeKind::TextBlock
            | NodeKind::CodeBlock
            | NodeKind::Divider
            | NodeKind::Contents
            | NodeKind::Table
            | NodeKind::TableRow
            | NodeKind::TableCell
            | NodeKind::TableHeader
            | NodeKind::HardBreak
            | NodeKind::Mention => None,
        }
    }

    /// The copy of the view that a block shows, if its database was copied.
    fn new_view(&self, element: &Element) -> Option<ViewId> {
        if NodeKind::from_name(&element.name)? != NodeKind::DatabaseBlock {
            return None;
        }
        let page: PageId = element_id(element, attribute::PAGE_ID)?;
        let view = element_id(element, attribute::VIEW_ID)?;
        Some(view_in(*self.pages.get(&page)?, view))
    }

    fn run(&self, run: &TextRun) -> TextRun {
        let marks = run.marks.iter();
        let marks: Marks = marks
            .filter(|(name, _)| MarkKind::from_name(name.mark_type()) != Some(MarkKind::Comment))
            .map(|(name, value)| (name.clone(), self.mark(name, value)))
            .collect();
        TextRun {
            text: run.text.clone(),
            marks,
        }
    }

    fn mark(&self, name: &MarkName, value: &MarkValue) -> MarkValue {
        let mut copy = value.clone();
        if let Some(Mark::Link { href }) = mark(name, value)
            && let Some(href) = self.new_address(&href)
            && let MarkValue::Attributes(attributes) = &mut copy
        {
            attributes.insert(attribute::HREF.to_owned(), href.as_str().into());
        }
        copy
    }

    fn new_address(&self, href: &LinkHref) -> Option<LinkHref> {
        match href.target() {
            LinkTarget::Page(page) => self.pages.get(&page).copied().map(LinkHref::page),
            LinkTarget::File(file) => self.files.get(&file).copied().map(LinkHref::file),
            LinkTarget::Web(_) => None,
        }
    }
}

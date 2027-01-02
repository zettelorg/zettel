//! Short ways to write blocks and documents down.

use uuid::Uuid;
use zettel_api::{
    Block, BlockContent, BlockId, FileId, Indent, Inline, LinkHref, Mark, PageId, ThreadId, UserId,
    ViewId,
};
use zettel_doc::blocks::{comment_mark, read, write};
use zettel_doc::engine::{ClientId, DocEngine, Edit, Element, Node, OctoEngine, TextRun, Tree};
use zettel_doc::schema::engine_config;

pub(crate) const PAGE: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120001";
pub(crate) const FILE: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120002";
pub(crate) const USER: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120003";
pub(crate) const VIEW: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120004";

pub(crate) fn page_id() -> PageId {
    PageId(Uuid::parse_str(PAGE).unwrap())
}

pub(crate) fn view_id() -> ViewId {
    ViewId(Uuid::parse_str(VIEW).unwrap())
}

pub(crate) fn file_id() -> FileId {
    FileId(Uuid::parse_str(FILE).unwrap())
}

pub(crate) fn user_id() -> UserId {
    UserId(Uuid::parse_str(USER).unwrap())
}

pub(crate) fn block_id(id: &str) -> BlockId {
    BlockId::try_from(id.to_owned()).unwrap()
}

pub(crate) fn text(text: &str) -> Inline {
    marked(text, &[])
}

pub(crate) fn marked(text: &str, marks: &[Mark]) -> Inline {
    Inline::Text {
        text: text.to_owned(),
        marks: marks.to_vec(),
    }
}

pub(crate) fn link(address: &str) -> Mark {
    let href = LinkHref::parse(address).unwrap();
    Mark::Link { href }
}

pub(crate) fn paragraph(line: &str) -> BlockContent {
    BlockContent::Paragraph {
        text: vec![text(line)],
    }
}

/// A block with the id `id`, `indent` levels deep.
pub(crate) fn block(id: &str, indent: u8, content: BlockContent) -> Block {
    Block {
        id: Some(block_id(id)),
        indent: Indent::try_from(indent).unwrap(),
        content,
    }
}

pub(crate) fn tree(children: Vec<Node>) -> Tree {
    Tree::from(children)
}

pub(crate) fn text_block(line: &str) -> Element {
    Element::new("textBlock").with_child(TextRun::new(line))
}

/// The thread that tests call `name`: its bytes are the first of the id.
pub(crate) fn thread(name: &str) -> ThreadId {
    let mut bytes = [0; 16];
    bytes[..name.len()].copy_from_slice(name.as_bytes());
    ThreadId(Uuid::from_bytes(bytes))
}

/// Text with a comment on it, of the thread that tests call `name`.
pub(crate) fn commented(text: &str, name: &str) -> TextRun {
    let mark = comment_mark(thread(name));
    TextRun::new(text).with_mark(mark.name, mark.attributes)
}

/// An open page with these nodes.
pub(crate) fn page(nodes: Vec<Node>) -> OctoEngine {
    let mut page = OctoEngine::create(ClientId::random(), engine_config()).unwrap();
    make(&mut page, &[Edit::ReplaceAll { nodes }]);
    page
}

/// Makes changes that were planned for the page as it is.
#[track_caller]
pub(crate) fn make(page: &mut OctoEngine, edits: &[Edit]) {
    for edit in edits {
        page.edit(page.revision(), edit).unwrap();
    }
}

/// What becomes of blocks that go into a document and come out again.
pub(crate) fn through_a_document(blocks: &[Block]) -> Vec<Block> {
    read(&page(write(blocks).unwrap()).tree().unwrap())
}

/// The blocks without ids, those of mentions included.
pub(crate) fn without_ids(blocks: &[Block]) -> Vec<Block> {
    let mut json = serde_json::to_value(blocks).unwrap();
    for block in json.as_array_mut().unwrap() {
        remove_ids(block);
    }
    serde_json::from_value(json).unwrap()
}

fn remove_ids(json: &mut serde_json::Value) {
    if let Some(id) = json.get_mut("id") {
        *id = serde_json::Value::Null;
    }
    if let Some(entries) = json.as_object_mut() {
        entries.values_mut().for_each(remove_ids);
    } else if let Some(values) = json.as_array_mut() {
        values.iter_mut().for_each(remove_ids);
    }
}

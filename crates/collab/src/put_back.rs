//! Puts text back that somebody deleted without having seen it.

use zettel_doc::engine::{AttrValue, Edit, Element, Node, NodePath, TextRun, Tree, UnseenText};

use crate::slot::{Note, NoteKey};

const PARAGRAPH: &str = "textBlock";
const CODE: &str = "codeBlock";
const ID: &str = "id";
const INDENT: &str = "indent";

impl NoteKey {
    /// The id of the block that holds a rescued text, whoever put it back. The browsers use the same
    /// one, so whoever finds it on the page has nothing left to do.
    fn block_id(self) -> String {
        format!("r{}-{}", self.client.get(), self.clock)
    }
}

/// What the planner knows of a block at the top of the page.
#[derive(Clone)]
struct Block {
    id: Option<String>,
    indent: Option<AttrValue>,
    /// This call has put it there.
    is_new: bool,
}

impl Block {
    fn read(node: &Node) -> Self {
        let attribute = |name| match node {
            Node::Element(element) => element.attributes.get(name).cloned(),
            Node::Text(_) | Node::Foreign => None,
        };
        let id = attribute(ID)
            .as_ref()
            .and_then(AttrValue::as_text)
            .map(str::to_owned);
        Self {
            id,
            indent: attribute(INDENT),
            is_new: false,
        }
    }
}

/// The edits that put these texts back, to be made one after the other. A text that is on the page
/// already, in the block of its name, needs none.
///
/// Each goes into a block of its own: after the block that it was in, of which there may be a copy;
/// else after the one before that; at the start, if there was none before it; and at the end of the
/// page when nothing is known of its place.
pub(crate) fn plan(tree: &Tree, notes: &[Note]) -> Vec<Edit> {
    let mut page: Vec<_> = tree.children.iter().map(Block::read).collect();
    let mut edits = Vec::new();
    for Note { key, text } in notes {
        let id = key.block_id();
        if find(&page, &id).is_some() {
            continue;
        }
        let index = place(&page, text);
        let beside = index.checked_sub(1).and_then(|before| page.get(before));
        let indent = beside.and_then(|block| block.indent.clone());
        edits.push(Edit::Insert {
            parent: NodePath::ROOT,
            index,
            nodes: vec![block(text, &id, indent.clone()).into()],
        });
        let new = Block {
            id: Some(id),
            indent,
            is_new: true,
        };
        page.insert(index, new);
    }
    edits
}

fn find(page: &[Block], id: &str) -> Option<usize> {
    page.iter()
        .position(|block| block.id.as_deref() == Some(id))
}

fn place(page: &[Block], text: &UnseenText) -> usize {
    let after = |id: &Option<String>| Some(find(page, id.as_deref()?)? + 1);
    let was_first = text.block.is_some() && text.after.is_none();
    let known = after(&text.block)
        .or_else(|| after(&text.after))
        .or(was_first.then_some(0));
    let index = known.unwrap_or(page.len());
    // Several texts from the same place keep their order.
    let new = page.iter().skip(index).take_while(|block| block.is_new);
    index + new.count()
}

fn block(text: &UnseenText, id: &str, indent: Option<AttrValue>) -> Element {
    let name = match text.element.as_deref() {
        Some(CODE) => CODE,
        Some(_) | None => PARAGRAPH,
    };
    let block = Element::new(name).with_attribute(ID, id);
    let block = match indent {
        Some(indent) => block.with_attribute(INDENT, indent),
        None => block,
    };
    block.with_child(TextRun::new(&text.text))
}

#[cfg(test)]
mod tests {
    use zettel_doc::engine::{ClientId, Config, DocEngine, OctoEngine};

    use super::*;

    fn unseen(clock: u64, block: Option<&str>, after: Option<&str>) -> Note {
        Note::from(UnseenText {
            client: ClientId::new(7).unwrap(),
            clock,
            text: format!("text {clock}"),
            element: Some(PARAGRAPH.to_owned()),
            block: block.map(str::to_owned),
            after: after.map(str::to_owned),
        })
    }

    fn page(ids: &[&str]) -> OctoEngine {
        let mut engine = OctoEngine::create(ClientId::new(1).unwrap(), Config::new([])).unwrap();
        let nodes = ids
            .iter()
            .map(|id| Element::new(PARAGRAPH).with_attribute(ID, *id).into());
        let nodes = nodes.collect();
        engine
            .edit(engine.revision(), &Edit::ReplaceAll { nodes })
            .unwrap();
        engine
    }

    /// The ids on the page after the texts were put back.
    fn after(engine: &mut OctoEngine, notes: &[Note]) -> Vec<String> {
        for edit in plan(&engine.tree().unwrap(), notes) {
            engine.edit(engine.revision(), &edit).unwrap();
        }
        let tree = engine.tree().unwrap();
        let blocks = tree.children.iter().map(Block::read);
        blocks.map(|block| block.id.unwrap()).collect()
    }

    #[test]
    fn text_goes_to_the_first_place_that_is_known() {
        for (block, before, expected) in [
            (Some("b"), Some("c"), ["a", "b", "r7-1", "c"]),
            (Some("gone"), Some("a"), ["a", "r7-1", "b", "c"]),
            (Some("gone"), None, ["r7-1", "a", "b", "c"]),
            (Some("gone"), Some("gone too"), ["a", "b", "c", "r7-1"]),
            (None, None, ["a", "b", "c", "r7-1"]),
        ] {
            let texts = [unseen(1, block, before)];
            assert_eq!(after(&mut page(&["a", "b", "c"]), &texts), expected);
        }
    }

    #[test]
    fn several_texts_keep_their_order() {
        let texts = [
            unseen(1, Some("a"), None),
            unseen(5, Some("a"), None),
            unseen(9, None, None),
            unseen(12, None, None),
        ];
        let expected = ["a", "r7-1", "r7-5", "b", "r7-9", "r7-12"];
        assert_eq!(after(&mut page(&["a", "b"]), &texts), expected);
    }

    #[test]
    fn the_same_text_is_put_back_once() {
        let mut engine = page(&["a"]);
        let texts = [unseen(1, Some("a"), None)];
        after(&mut engine, &texts);
        assert_eq!(after(&mut engine, &texts), ["a", "r7-1"]);
    }

    #[test]
    fn code_stays_code_and_a_cell_becomes_a_paragraph() {
        for (element, name) in [
            (Some("codeBlock"), CODE),
            (Some("tableCell"), PARAGRAPH),
            (None, PARAGRAPH),
        ] {
            let element = element.map(str::to_owned);
            let text = UnseenText {
                element,
                ..unseen(1, None, None).text
            };
            assert_eq!(block(&text, "x", None).name, name);
        }
    }

    #[test]
    fn it_stands_as_deep_as_its_neighbour() {
        let deep = Element::new(PARAGRAPH)
            .with_attribute(ID, "a")
            .with_attribute(INDENT, 2);
        let tree = Tree::from(vec![deep.into()]);
        let edits = plan(&tree, &[unseen(1, Some("a"), None)]);
        let Edit::Insert { nodes, .. } = &edits[0] else {
            panic!("an insert")
        };
        assert_eq!(Block::read(&nodes[0]).indent, Some(2.into()));
    }
}

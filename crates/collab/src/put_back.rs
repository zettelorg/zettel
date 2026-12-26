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
    /// All of its text, if it has nothing else in it.
    text: Option<String>,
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
            text: text_of(node),
            indent: attribute(INDENT),
            is_new: false,
        }
    }
}

fn text_of(node: &Node) -> Option<String> {
    let Node::Element(element) = node else {
        return None;
    };
    match &element.children[..] {
        [Node::Text(runs)] => Some(runs.iter().map(|run| run.text.as_str()).collect()),
        _ => None,
    }
}

fn read(tree: &Tree) -> Vec<Block> {
    tree.children.iter().map(Block::read).collect()
}

/// A block that text was put back into, as it was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Placed {
    pub(crate) block: String,
    pub(crate) text: UnseenText,
}

/// The edits that put these texts back, to be made one after the other, and the blocks they make. A
/// text that is on the page already, in the block of its name, needs none.
///
/// Each goes into a block of its own: after the block that it was in, of which there may be a copy;
/// else after the one before that; at the start, if there was none before it; and at the end of the
/// page when nothing is known of its place.
pub(crate) fn plan(tree: &Tree, notes: &[Note]) -> (Vec<Edit>, Vec<Placed>) {
    let mut page = read(tree);
    let (mut edits, mut placed) = (Vec::new(), Vec::new());
    for note in notes {
        if has_in_place(&page, note) {
            continue;
        }
        let text = &note.text;
        let id = free_id(&page, note.key);
        let index = place(&page, text);
        let beside = index.checked_sub(1).and_then(|before| page.get(before));
        let indent = beside.and_then(|block| block.indent.clone());
        edits.push(Edit::Insert {
            parent: NodePath::ROOT,
            index,
            nodes: vec![block(text, &id, indent.clone()).into()],
        });
        let new = Block {
            id: Some(id.clone()),
            text: Some(text.text.clone()),
            indent,
            is_new: true,
        };
        page.insert(index, new);
        placed.push(Placed {
            block: id,
            text: text.clone(),
        });
    }
    (edits, placed)
}

/// Whether the text is on the page, in a block that is named after it. The name alone says nothing:
/// anybody can give it to a block, and the text may have been changed since.
pub(crate) fn is_in_place(tree: &Tree, note: &Note) -> bool {
    has_in_place(&read(tree), note)
}

fn has_in_place(page: &[Block], note: &Note) -> bool {
    let name = note.key.block_id();
    page.iter().any(|block| {
        let rest = block.id.as_deref().and_then(|id| id.strip_prefix(&name));
        let is_named = rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
        let text = block.text.as_deref().unwrap_or_default();
        is_named && text.contains(&note.text.text)
    })
}

/// The name of the note, with a number behind it if another block has that already.
fn free_id(page: &[Block], key: NoteKey) -> String {
    let name = key.block_id();
    let numbered = (1..).map(|number| format!("{name}.{number}"));
    let mut names = std::iter::once(name.clone()).chain(numbered);
    let free = names.find(|name| find(page, name).is_none());
    free.unwrap_or(name)
}

/// What a block that was put back has, and what is left of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Correction {
    pub(crate) block: String,
    pub(crate) old: String,
    pub(crate) new: String,
}

/// The edits for these corrections. What others have added to the block since stays, and so does
/// everything if they have changed the text itself: a word too many is better than one too few.
pub(crate) fn corrected(tree: &Tree, corrections: &[Correction]) -> Vec<Edit> {
    let mut page = read(tree);
    let mut edits = Vec::new();
    for Correction { block, old, new } in corrections {
        let Some(index) = find(&page, block) else {
            continue;
        };
        let text = page.get(index).and_then(|block| block.text.clone());
        let Some(text) = text.filter(|text| text.matches(old.as_str()).count() == 1) else {
            continue;
        };
        if new.is_empty() && text == *old {
            page.remove(index);
            edits.push(Edit::Replace {
                parent: NodePath::ROOT,
                range: index..index + 1,
                nodes: Vec::new(),
            });
            continue;
        }
        let before = text.split(old.as_str()).next().unwrap_or_default();
        let start = before.encode_utf16().count();
        edits.push(Edit::ReplaceText {
            text: NodePath::from([index, 0]),
            range: start..start + old.encode_utf16().count(),
            runs: (!new.is_empty())
                .then(|| TextRun::new(new))
                .into_iter()
                .collect(),
        });
        if let Some(block) = page.get_mut(index) {
            block.text = Some(text.replacen(old.as_str(), new, 1));
        }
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
            clocks: std::iter::once(clock..clock + 6).collect(),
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
        for edit in plan(&engine.tree().unwrap(), notes).0 {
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
        let (edits, _) = plan(&tree, &[unseen(1, Some("a"), None)]);
        let Edit::Insert { nodes, .. } = &edits[0] else {
            panic!("an insert")
        };
        assert_eq!(Block::read(&nodes[0]).indent, Some(2.into()));
    }
}

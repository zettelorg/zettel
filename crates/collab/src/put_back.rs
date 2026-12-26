//! Puts text back that somebody deleted without having seen it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use zettel_doc::engine::{
    AttrValue, Edit, Element, Erased, Node, NodePath, Remains, TextRun, Tree, UnseenText, Written,
};

use crate::note::{Note, NoteKey};

const PARAGRAPH: &str = "textBlock";
const CODE: &str = "codeBlock";
const ID: &str = "id";
const INDENT: &str = "indent";

impl NoteKey {
    /// The id of the block that a rescued text goes into. The browsers use the same one, so there can be
    /// two blocks of that name, and it says nothing about what is in one. Nothing is decided by it.
    fn block_id(self) -> String {
        format!("r{}-{}", self.client.get(), self.clock)
    }
}

/// A block at the top of the page.
struct Block<'a> {
    node: &'a Node,
    id: Option<&'a str>,
}

impl<'a> Block<'a> {
    fn read(node: &'a Node) -> Self {
        let id = attribute(node, ID).and_then(AttrValue::as_text);
        Self { node, id }
    }
}

fn attribute<'a>(node: &'a Node, name: &str) -> Option<&'a AttrValue> {
    match node {
        Node::Element(element) => element.attributes.get(name),
        Node::Text(_) | Node::Foreign => None,
    }
}

/// The blocks of a page, to be found by their ids. If two have the same, it is the first: this only says
/// where a text goes. It is read once for all that has to be done, so the
/// work grows with the page *and* with the number of texts, and never with one times the other.
struct Page<'a> {
    blocks: Vec<Block<'a>>,
    places: HashMap<&'a str, usize>,
}

impl<'a> Page<'a> {
    fn read(tree: &'a Tree) -> Self {
        let blocks: Vec<_> = tree.children.iter().map(Block::read).collect();
        let mut places = HashMap::new();
        for (index, block) in blocks.iter().enumerate() {
            if let Some(id) = block.id {
                places.entry(id).or_insert(index);
            }
        }
        Self { blocks, places }
    }

    /// Before which block a text goes, by where it was.
    fn place(&self, text: &UnseenText) -> usize {
        let after = |id: &Option<String>| Some(self.places.get(id.as_deref()?)? + 1);
        let was_first = text.block.is_some() && text.after.is_none();
        let known = after(&text.block)
            .or_else(|| after(&text.after))
            .or(was_first.then_some(0));
        known.unwrap_or(self.blocks.len())
    }
}

/// A text that the server has put back.
#[derive(Debug, Clone)]
pub(crate) struct Placed {
    /// With the clocks that it had, without what its author has deleted since.
    pub(crate) text: Remains,
    /// The same characters on the page. Anybody can have a block of the same name, or type in this one.
    pub(crate) written: Written,
}

/// Letters that the server has put back, and that their author does not want.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Withdrawal {
    pub(crate) written: Written,
    pub(crate) letters: Vec<Range<u64>>,
}

impl Placed {
    /// What has to go because of this deletion.
    pub(crate) fn withdrawal(&self, erased: &Erased) -> Option<Withdrawal> {
        let gone = self.text.among(erased.clocks(self.text.original().client));
        let first = self.written.letters.start;
        let units = self.text.units(&gone).into_iter();
        let letters: Vec<_> = units
            .map(|units| first + units.start..first + units.end)
            .collect();
        let written = self.written.clone();
        (!letters.is_empty()).then_some(Withdrawal { written, letters })
    }

    /// The memory that it takes.
    pub(crate) fn bytes(&self) -> usize {
        size_of::<Self>() + self.text.bytes()
    }
}

/// An edit, and the texts that it puts back, in the order in which it writes them.
pub(crate) type Step = (Edit, Vec<UnseenText>);

/// The edits that put these texts back, to be made one after the other.
///
/// Each text goes into a block of its own: after the block that it was in, of which there may be a
/// copy; else after the one before that; at the start, if there was none before it; and at the end of
/// the page when nothing is known of its place. Those for the same place go there with one edit.
pub(crate) fn plan(tree: &Tree, notes: Vec<Note>) -> Vec<Step> {
    let page = Page::read(tree);
    let mut taken: HashSet<String> = HashSet::new();
    let mut places: BTreeMap<usize, (Vec<Node>, Vec<UnseenText>)> = BTreeMap::new();
    for Note { key, text } in notes {
        let id = free_id(&page, &taken, key);
        taken.insert(id.clone());
        let index = page.place(&text);
        let beside = index.checked_sub(1).and_then(|at| page.blocks.get(at));
        let indent = beside.and_then(|beside| attribute(beside.node, INDENT));
        let (nodes, texts) = places.entry(index).or_default();
        nodes.push(block(&text, &id, indent.cloned()).into());
        texts.push(text);
    }
    let step = |(index, (nodes, texts))| {
        let parent = NodePath::ROOT;
        let edit = Edit::Insert {
            parent,
            index,
            nodes,
        };
        (edit, texts)
    };
    // From the end, so that every index is still right when its turn comes.
    places.into_iter().rev().map(step).collect()
}

/// The name of the note, with a number behind it if another block has that already.
fn free_id(page: &Page<'_>, taken: &HashSet<String>, key: NoteKey) -> String {
    let name = key.block_id();
    let is_free = |id: &String| !page.places.contains_key(id.as_str()) && !taken.contains(id);
    let numbered = (1..).map(|number| format!("{name}.{number}"));
    let mut names = std::iter::once(name.clone()).chain(numbered);
    names.find(is_free).unwrap_or(name)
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
        for (edit, _) in plan(&engine.tree().unwrap(), notes.to_vec()) {
            engine.edit(engine.revision(), &edit).unwrap();
        }
        let tree = engine.tree().unwrap();
        let blocks = tree.children.iter().map(Block::read);
        blocks.map(|block| block.id.unwrap().to_owned()).collect()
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
    fn a_name_that_is_taken_gets_a_number() {
        let mut engine = page(&["a", "r7-1"]);
        let texts = [unseen(1, Some("a"), None)];
        assert_eq!(after(&mut engine, &texts), ["a", "r7-1.1", "r7-1"]);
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
        let steps = plan(&tree, vec![unseen(1, Some("a"), None)]);
        let Edit::Insert { nodes, .. } = &steps[0].0 else {
            panic!("an insert")
        };
        assert_eq!(attribute(&nodes[0], INDENT), Some(&2.into()));
    }
}

//! Puts text back that somebody deleted without having seen it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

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

    /// All of its text, if it has nothing else in it.
    fn text(&self) -> Option<String> {
        let Node::Element(element) = self.node else {
            return None;
        };
        match &element.children[..] {
            [Node::Text(runs)] => Some(runs.iter().map(|run| run.text.as_str()).collect()),
            _ => None,
        }
    }
}

fn attribute<'a>(node: &'a Node, name: &str) -> Option<&'a AttrValue> {
    match node {
        Node::Element(element) => element.attributes.get(name),
        Node::Text(_) | Node::Foreign => None,
    }
}

/// The blocks of a page, to be found by their ids. It is read once for all that has to be done, so the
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

    /// Which of the texts are on the page, in a block that is named after them. The name alone says
    /// nothing: anybody can give it to a block, and the text may have been changed since.
    fn in_place(&self, notes: &[Note]) -> HashSet<NoteKey> {
        let mut named: HashMap<String, &Note> = HashMap::new();
        named.extend(notes.iter().map(|note| (note.key.block_id(), note)));
        let mut found = HashSet::new();
        for block in &self.blocks {
            let name = block.id.and_then(|id| id.split('.').next());
            let Some(note) = name.and_then(|name| named.get(name)) else {
                continue;
            };
            let text = block.text().unwrap_or_default();
            if text.contains(&note.text.text) {
                found.insert(note.key);
            }
        }
        found
    }
}

/// See [`Page::in_place`].
pub(crate) fn in_place(tree: &Tree, notes: &[Note]) -> HashSet<NoteKey> {
    Page::read(tree).in_place(notes)
}

/// A block that text was put back into, as it was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Placed {
    pub(crate) block: String,
    pub(crate) text: UnseenText,
}

/// What a block that was put back had, and what of that its author has deleted after all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Correction {
    block: String,
    /// The letters, and whether each is to go.
    letters: Vec<(char, bool)>,
}

impl Correction {
    /// `left` is what is left of the text in `placed`.
    pub(crate) fn new(placed: &Placed, left: &UnseenText) -> Self {
        let mut kept = left.clocks.clone();
        kept.sort_unstable_by_key(|range| range.start);
        let is_kept = |clock: u64| {
            let at = kept.partition_point(|range| range.end <= clock);
            kept.get(at).is_some_and(|range| range.start <= clock)
        };
        let mut clocks = placed.text.clocks.iter().cloned().flatten();
        let letter = |letter: char| {
            let mut units = clocks.by_ref().take(letter.len_utf16());
            // Both halves are read, whatever the first one says.
            let gone = units.by_ref().filter(|clock| !is_kept(*clock)).count();
            (letter, gone > 0)
        };
        Self {
            block: placed.block.clone(),
            letters: placed.text.text.chars().map(letter).collect(),
        }
    }

    /// Which letters of the block go, as ranges of UTF-16 units, or `None` when the text is not in there
    /// any more. Others may have typed before, behind or in it. If a letter could be one of theirs, it
    /// stays: one too many is better than one too few.
    fn ranges_in(&self, text: &str) -> Option<Vec<Range<usize>>> {
        let page: Vec<char> = text.chars().collect();
        let first = in_order(page.iter().enumerate(), self.letters.iter())?;
        let mut last = in_order(page.iter().enumerate().rev(), self.letters.iter().rev())?;
        last.reverse();
        let places = first.into_iter().zip(last).zip(&self.letters);
        let gone = places.filter(|((first, last), (_, goes))| *goes && first == last);
        let gone: HashSet<usize> = gone.map(|((place, _), _)| place).collect();
        let mut ranges: Vec<Range<usize>> = Vec::new();
        let mut unit = 0;
        for (place, letter) in page.iter().enumerate() {
            let end = unit + letter.len_utf16();
            if gone.contains(&place) {
                match ranges.last_mut() {
                    Some(range) if range.end == unit => range.end = end,
                    Some(_) | None => ranges.push(unit..end),
                }
            }
            unit = end;
        }
        Some(ranges)
    }
}

/// Where each of the letters is on the page, taking the first one that fits.
fn in_order<'a>(
    page: impl Iterator<Item = (usize, &'a char)>,
    letters: impl Iterator<Item = &'a (char, bool)>,
) -> Option<Vec<usize>> {
    let mut letters = letters.peekable();
    let mut places = Vec::new();
    for (place, letter) in page {
        if letters.next_if(|(wanted, _)| wanted == letter).is_some() {
            places.push(place);
        }
    }
    letters.peek().is_none().then_some(places)
}

/// A correction in more pieces than this is not made. Each costs as much as an edit.
const MOST_RANGES: usize = 100;

/// The edits that correct what was put back earlier and put these texts back, to be made one after the
/// other, and the blocks they make. A text that is on the page already, in the block of its name,
/// needs none.
///
/// Each text goes into a block of its own: after the block that it was in, of which there may be a
/// copy; else after the one before that; at the start, if there was none before it; and at the end of
/// the page when nothing is known of its place. Those for the same place go there with one edit.
pub(crate) fn plan(
    tree: &Tree,
    corrections: &[Correction],
    notes: &[Note],
) -> (Vec<Edit>, Vec<Placed>) {
    let page = Page::read(tree);
    let (new, placed) = new_blocks(&page, notes);
    let mut edits: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (index, nodes) in new {
        let parent = NodePath::ROOT;
        let edit = Edit::Insert {
            parent,
            index,
            nodes,
        };
        // Behind what happens to the block that is there now: from the end, that comes first.
        edits.insert((index, 0), vec![edit]);
    }
    for correction in corrections {
        if let Some((index, corrected)) = corrected(&page, correction) {
            edits.insert((index, 1), corrected);
        }
    }
    // From the end, so that every index is still right when its turn comes.
    (edits.into_values().rev().flatten().collect(), placed)
}

/// The blocks for these texts, by the index they go to.
fn new_blocks(page: &Page<'_>, notes: &[Note]) -> (BTreeMap<usize, Vec<Node>>, Vec<Placed>) {
    let there = page.in_place(notes);
    let mut taken: HashSet<String> = HashSet::new();
    let (mut new, mut placed) = (BTreeMap::<_, Vec<_>>::new(), Vec::new());
    for note in notes.iter().filter(|note| !there.contains(&note.key)) {
        let id = free_id(page, &taken, note.key);
        taken.insert(id.clone());
        let index = page.place(&note.text);
        let beside = index.checked_sub(1).and_then(|at| page.blocks.get(at));
        let indent = beside.and_then(|beside| attribute(beside.node, INDENT));
        let node = block(&note.text, &id, indent.cloned());
        new.entry(index).or_default().push(node.into());
        placed.push(Placed {
            block: id,
            text: note.text.clone(),
        });
    }
    (new, placed)
}

/// The name of the note, with a number behind it if another block has that already.
fn free_id(page: &Page<'_>, taken: &HashSet<String>, key: NoteKey) -> String {
    let name = key.block_id();
    let is_free = |id: &String| !page.places.contains_key(id.as_str()) && !taken.contains(id);
    let numbered = (1..).map(|number| format!("{name}.{number}"));
    let mut names = std::iter::once(name.clone()).chain(numbered);
    names.find(is_free).unwrap_or(name)
}

/// The edits for a correction, and the block they are in. Only the letters that go are touched, so
/// whatever others have typed around them stays where it is, also what they type at this moment.
fn corrected(page: &Page<'_>, correction: &Correction) -> Option<(usize, Vec<Edit>)> {
    let index = *page.places.get(correction.block.as_str())?;
    let text = page.blocks.get(index)?.text()?;
    let ranges = correction.ranges_in(&text)?;
    let units = text.encode_utf16().count();
    if ranges.len() == 1 && ranges.first() == Some(&(0..units)) {
        let edit = Edit::Replace {
            parent: NodePath::ROOT,
            range: index..index + 1,
            nodes: Vec::new(),
        };
        return Some((index, vec![edit]));
    }
    if ranges.len() > MOST_RANGES {
        return None;
    }
    let delete = |range| Edit::ReplaceText {
        text: NodePath::from([index, 0]),
        range,
        runs: Vec::new(),
    };
    Some((index, ranges.into_iter().rev().map(delete).collect()))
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
        for edit in plan(&engine.tree().unwrap(), &[], notes).0 {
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
        let (edits, _) = plan(&tree, &[], &[unseen(1, Some("a"), None)]);
        let Edit::Insert { nodes, .. } = &edits[0] else {
            panic!("an insert")
        };
        assert_eq!(attribute(&nodes[0], INDENT), Some(&2.into()));
    }
}

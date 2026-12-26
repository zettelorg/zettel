//! Editors for the tests: plain Yjs documents that type, delete, format and move blocks.

use std::sync::{Arc, Mutex};

use y_octo::{
    Any, Doc, DocOptions, Id, Subscription, TextAttributes, TextDeltaOp, TextInsert, XMLElement,
    XMLFragment, XMLText, merge_updates_v1,
};

/// Always the same numbers for the same seed.
pub(crate) struct Random(u64);

impl Random {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 8
    }

    pub(crate) fn below(&mut self, count: usize) -> usize {
        usize::try_from(self.next()).unwrap() % count.max(1)
    }

    pub(crate) fn byte(&mut self) -> u8 {
        self.next().to_le_bytes()[0]
    }

    pub(crate) fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub(crate) fn shuffle<T>(&mut self, items: &mut [T]) {
        for last in (1..items.len()).rev() {
            items.swap(last, self.below(last + 1));
        }
    }
}

/// Gives out characters that no document has yet, some of them two UTF-16 units long. After
/// 20,000 of them they come again.
#[derive(Default)]
pub(crate) struct Letters(u32);

impl Letters {
    pub(crate) fn word(&mut self, len: usize) -> String {
        (0..len)
            .map(|_| {
                self.0 += 1;
                let start = if self.0.is_multiple_of(4) {
                    0x2_0000
                } else {
                    0x4E00
                };
                char::from_u32(start + self.0 % 20_000).unwrap()
            })
            .collect()
    }
}

/// One editor. Its document sends every change it makes itself.
pub(crate) struct Peer {
    doc: Doc,
    root: XMLFragment,
    sent: Arc<Mutex<Vec<Vec<u8>>>>,
    _subscription: Subscription,
    /// Every character it has typed, and the block it typed it into.
    typed: Vec<(char, Id)>,
    /// Every character it has seen and deleted, alone or with its block.
    deleted: Vec<char>,
    deleted_blocks: Vec<Id>,
}

impl Peer {
    pub(crate) fn new(client: u64) -> Self {
        let doc = DocOptions::from_identity(client, String::new()).build();
        let root = doc.get_or_create_xml_fragment("default").unwrap();
        let sent = Arc::<Mutex<Vec<Vec<u8>>>>::default();
        let sink = Arc::clone(&sent);
        let subscription = doc.subscribe(move |event| {
            if event.local {
                sink.lock().unwrap().push(event.update.clone());
            }
        });
        Self {
            doc,
            root,
            sent,
            _subscription: subscription,
            typed: Vec::new(),
            deleted: Vec::new(),
            deleted_blocks: Vec::new(),
        }
    }

    pub(crate) fn receive(&mut self, update: &[u8]) {
        self.doc.apply_update_from_binary_v1(update).unwrap();
    }

    pub(crate) fn take(&self) -> Vec<Vec<u8>> {
        std::mem::take(&mut *self.sent.lock().unwrap())
    }

    /// Makes one random change, which may turn out to be none.
    pub(crate) fn take_one(
        &mut self,
        random: &mut Random,
        letters: &mut Letters,
    ) -> Option<Vec<u8>> {
        self.edit(random, letters);
        self.take().pop()
    }

    /// A block, to change it in a way that is not random.
    pub(crate) fn block(&self, index: usize) -> XMLElement {
        self.blocks()[index].clone()
    }

    /// The text in a block.
    pub(crate) fn text(&self, index: usize) -> XMLText {
        let text = self.block(index).first_child();
        text.and_then(|child| child.to_xml_text()).unwrap()
    }

    /// How many characters it has seen and deleted so far.
    pub(crate) fn deletions(&self) -> usize {
        self.deleted.len()
    }

    /// Whether this character was among the first `count` that it deleted.
    pub(crate) fn has_deleted(&self, letter: char, count: usize) -> bool {
        self.deleted[..count].contains(&letter)
    }

    pub(crate) fn everything(&self) -> Vec<u8> {
        self.doc.encode_update_v1().unwrap()
    }

    fn blocks(&self) -> Vec<XMLElement> {
        self.root
            .iter()
            .filter_map(|child| child.to_xml_element())
            .collect()
    }

    /// Makes one random change.
    pub(crate) fn edit(&mut self, random: &mut Random, letters: &mut Letters) {
        let blocks = self.blocks();
        if blocks.is_empty() || random.chance(10) {
            let index = random.below(blocks.len() + 1);
            return self.add_block(index, &letters.word(3));
        }
        if blocks.len() > 2 && random.chance(8) {
            return self.delete_block(random.below(blocks.len()));
        }
        let mut block = blocks[random.below(blocks.len())].clone();
        if random.chance(10) {
            let indent = i32::try_from(random.below(9)).unwrap();
            return block.set_attribute("indent", Any::Integer(indent)).unwrap();
        }
        let Some(mut text) = block.first_child().and_then(|child| child.to_xml_text()) else {
            return;
        };
        let content = text_of(&text);
        let bounds = [
            random.below(content.len() + 1),
            random.below(content.len() + 1),
        ];
        let (from, to) = (bounds[0].min(bounds[1]), bounds[0].max(bounds[1]));
        let units =
            |characters: &[char]| -> u64 { characters.iter().map(|c| c.len_utf16() as u64).sum() };
        let (at, len) = (units(&content[..from]), units(&content[from..to]));
        match random.below(10) {
            0..=4 => {
                let length = 1 + random.below(3);
                let word = letters.word(length);
                text.insert(at, &word).unwrap();
                self.remember(&word, &block);
            }
            5 | 6 if len > 0 => {
                text.remove(at, len).unwrap();
                self.deleted.extend(&content[from..to]);
            }
            _ if len > 0 => {
                let name = ["bold", "italic"][random.below(2)];
                let value = if random.chance(70) {
                    Any::Object(Box::default())
                } else {
                    Any::Null
                };
                let format = TextAttributes::from([(name.to_owned(), value)]);
                text.format(at, len, format).unwrap();
            }
            _ => {}
        }
    }

    fn add_block(&mut self, index: usize, word: &str) {
        let mut block = self.doc.create_xml_element("textBlock").unwrap();
        let mut text = self.doc.create_xml_text().unwrap();
        text.insert(0, word).unwrap();
        block.push(text).unwrap();
        self.root.insert(index as u64, block).unwrap();
        self.remember(word, &self.blocks()[index].clone());
    }

    fn delete_block(&mut self, index: usize) {
        let block = self.blocks()[index].clone();
        self.deleted_blocks.push(block.id().unwrap());
        let texts = block.iter().filter_map(|child| child.to_xml_text());
        self.deleted.extend(texts.flat_map(|text| text_of(&text)));
        self.root.remove(index as u64, 1).unwrap();
    }

    /// The update that deletes a block.
    pub(crate) fn deletion(&mut self, index: usize) -> Vec<u8> {
        self.delete_block(index);
        merge(&self.take())
    }

    fn remember(&mut self, word: &str, block: &XMLElement) {
        let block = block.id().unwrap();
        self.typed
            .extend(word.chars().map(|letter| (letter, block)));
    }
}

/// Every character that somebody typed and nobody deleted, in order of its value.
pub(crate) fn surviving(peers: &[Peer]) -> Vec<char> {
    not_deleted(peers, |block_is_gone| !block_is_gone)
}

/// Every character that died with its block and that nobody who deleted the block had seen.
pub(crate) fn unseen(peers: &[Peer]) -> Vec<char> {
    not_deleted(peers, |block_is_gone| block_is_gone)
}

fn not_deleted(peers: &[Peer], wanted: impl Fn(bool) -> bool) -> Vec<char> {
    let deleted = |letter| peers.iter().any(|peer| peer.deleted.contains(letter));
    let gone = |block| peers.iter().any(|peer| peer.deleted_blocks.contains(block));
    let typed = peers.iter().flat_map(|peer| &peer.typed);
    let found = typed.filter(|(letter, block)| !deleted(letter) && wanted(gone(block)));
    let mut letters: Vec<_> = found.map(|(letter, _)| *letter).collect();
    letters.sort_unstable();
    letters
}

/// One update that does what these do.
pub(crate) fn merge(updates: &[Vec<u8>]) -> Vec<u8> {
    merge_updates_v1(updates).unwrap().encode_v1().unwrap()
}

fn text_of(text: &XMLText) -> Vec<char> {
    let mut content = Vec::new();
    for op in text.to_delta() {
        if let TextDeltaOp::Insert {
            insert: TextInsert::Text(text),
            ..
        } = op
        {
            content.extend(text.chars());
        }
    }
    content
}

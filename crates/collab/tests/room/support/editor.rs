//! An editor in a browser: a plain Yjs document that sends what it changes itself.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use y_octo::{
    Any, Doc, DocOptions, JwstCodecResult, Origin, Subscription, TextAttributes, TextDeltaOp,
    TextInsert, TransactionMut, Value, XMLElement, XMLFragment, XMLText,
    encode_state_vector_from_update_v1,
};
use zettel_doc::engine::lib0::write_uint;

pub(crate) struct Editor {
    doc: Doc,
    root: XMLFragment,
    sent: Arc<Mutex<Vec<Vec<u8>>>>,
    _subscription: Subscription,
}

/// A block as a person sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) id: String,
    pub(crate) text: String,
}

impl Editor {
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
        }
    }

    /// Takes what others wrote. Yjs tidies up after marks that came from elsewhere, where they are on nothing any
    /// more, and that is a change of this editor like any other: the updates that it has to send for it.
    pub(crate) fn receive(&mut self, update: &[u8]) -> Vec<Vec<u8>> {
        self.doc.apply_update_from_binary_v1(update).unwrap();
        std::mem::take(&mut self.sent.lock().unwrap())
    }

    /// Makes one change, which is one update.
    fn change(
        &self,
        change: impl FnOnce(&mut TransactionMut<'_>) -> JwstCodecResult<()>,
    ) -> Vec<u8> {
        self.doc
            .transact_mut(Origin::new("editor"), change)
            .unwrap();
        let mut sent = self.sent.lock().unwrap();
        assert_eq!(sent.len(), 1, "a change is one update");
        sent.remove(0)
    }

    fn elements(&self) -> Vec<XMLElement> {
        let children = self.root.iter();
        children
            .filter_map(|child| child.to_xml_element())
            .collect()
    }

    pub(crate) fn blocks(&self) -> Vec<Shown> {
        let id = |block: &XMLElement| match block.get_attribute("id") {
            Some(Value::Any(Any::String(id))) => id,
            Some(other) => panic!("an id is a string: {other:?}"),
            None => String::new(),
        };
        let shown = |block: &XMLElement| Shown {
            id: id(block),
            text: texts(block).iter().map(text_of).collect(),
        };
        self.elements().iter().map(shown).collect()
    }

    /// Makes a block to insert. Yjs types are made outside a change.
    fn block(&self, block: &Shown) -> XMLElement {
        let mut element = self.doc.create_xml_element("textBlock").unwrap();
        if !block.id.is_empty() {
            element.set_attribute("id", block.id.as_str()).unwrap();
        }
        let mut text = self.doc.create_xml_text().unwrap();
        text.insert(0, &block.text).unwrap();
        element.push(text).unwrap();
        element
    }

    pub(crate) fn add_block(&self, index: usize, id: &str, text: &str) -> Vec<u8> {
        let block = Shown {
            id: id.to_owned(),
            text: text.to_owned(),
        };
        let element = self.block(&block);
        self.change(|tx| tx.xml_fragment(&self.root)?.insert(index as u64, element))
    }

    /// Many blocks in one update, each with an id of its own.
    pub(crate) fn add_blocks(&self, count: usize, text: &str) -> Vec<u8> {
        let blocks = (0..count).map(|number| {
            self.block(&Shown {
                id: format!("b{number}"),
                text: text.to_owned(),
            })
        });
        let blocks: Vec<_> = blocks.collect();
        self.change(|tx| {
            let mut root = tx.xml_fragment(&self.root)?;
            for (index, block) in blocks.into_iter().enumerate() {
                root.insert(index as u64, block)?;
            }
            Ok(())
        })
    }

    /// A table with one row, and one letter in each cell.
    pub(crate) fn add_table(&self, cells: usize) -> Vec<u8> {
        let element = |name| self.doc.create_xml_element(name).unwrap();
        let mut row = element("tableRow");
        for _ in 0..cells {
            let mut text = self.doc.create_xml_text().unwrap();
            text.insert(0, "a").unwrap();
            let mut cell = element("tableCell");
            cell.push(text).unwrap();
            row.push(cell).unwrap();
        }
        let mut table = element("table");
        table.set_attribute("id", "t").unwrap();
        table.push(row).unwrap();
        self.change(|tx| tx.xml_fragment(&self.root)?.insert(0, table))
    }

    /// The bytes that delete a block and do not name what is in it, as no editor writes them.
    pub(crate) fn kill_without_naming(&self, index: usize) -> Vec<u8> {
        let id = self.elements()[index].id().unwrap();
        // No structs. One client with one deleted range, of one clock.
        let mut update = vec![0, 1];
        write_uint(&mut update, id.client);
        update.push(1);
        write_uint(&mut update, id.clock);
        update.push(1);
        update
    }

    pub(crate) fn type_at(&self, index: usize, offset: u64, typed: &str) -> Vec<u8> {
        let text = texts(&self.elements()[index]).remove(0);
        self.change(|tx| tx.xml_text(&text)?.insert(offset, typed))
    }

    /// Types at the start or the end of a block.
    pub(crate) fn type_in(&self, index: usize, at_end: bool, typed: &str) -> Vec<u8> {
        let text = texts(&self.elements()[index]).remove(0);
        let end = text_of(&text).encode_utf16().count() as u64;
        self.change(|tx| {
            tx.xml_text(&text)?
                .insert(if at_end { end } else { 0 }, typed)
        })
    }

    /// Adds text to the end of a block, in parts that are bold or not.
    pub(crate) fn type_formatted(&self, index: usize, parts: &[(&str, bool)]) -> Vec<u8> {
        let text = texts(&self.elements()[index]).remove(0);
        let at = text_of(&text).encode_utf16().count() as u64;
        self.change(|tx| write_formatted(tx, &text, at, parts))
    }

    /// A new block with text in parts that are bold or not.
    pub(crate) fn add_formatted(&self, index: usize, id: &str, parts: &[(&str, bool)]) -> Vec<u8> {
        let empty = Shown {
            id: id.to_owned(),
            text: String::new(),
        };
        let element = self.block(&empty);
        let text = texts(&element).remove(0);
        self.change(|tx| {
            tx.xml_fragment(&self.root)?.insert(index as u64, element)?;
            write_formatted(tx, &text, 0, parts)
        })
    }

    pub(crate) fn erase_in(&self, index: usize, from: u64, len: u64) -> Vec<u8> {
        let text = texts(&self.elements()[index]).remove(0);
        self.change(|tx| tx.xml_text(&text)?.remove(from, len))
    }

    pub(crate) fn delete_block(&self, index: usize) -> Vec<u8> {
        self.change(|tx| tx.xml_fragment(&self.root)?.remove(index as u64, 1))
    }

    /// As editors move a block: they delete it and insert a copy.
    pub(crate) fn move_block(&self, from: usize, to: usize) -> Vec<u8> {
        let copy = self.block(&self.blocks()[from]);
        self.change(|tx| {
            let mut root = tx.xml_fragment(&self.root)?;
            root.remove(from as u64, 1)?;
            root.insert(to as u64, copy)
        })
    }

    pub(crate) fn everything(&self) -> Vec<u8> {
        self.doc.encode_update_v1().unwrap()
    }

    pub(crate) fn state_vector(&self) -> Vec<u8> {
        encode_state_vector_from_update_v1(&self.everything()).unwrap()
    }

    /// How much of each client it has.
    pub(crate) fn clocks(&self) -> BTreeMap<u64, u64> {
        let state = self.doc.get_state_vector();
        state
            .iter()
            .map(|(client, clock)| (*client, *clock))
            .collect()
    }

    /// The letters of every text as they read, each with its client and its clock.
    pub(crate) fn named_letters(&self) -> Vec<Vec<(u64, u64, char)>> {
        let named = |text: XMLText| {
            let mut letters = Vec::new();
            for run in text.identity_runs().unwrap() {
                let mut clock = run.id.clock;
                if let TextInsert::Text(text) = run.insert {
                    for letter in text.chars() {
                        letters.push((run.id.client, clock, letter));
                        clock += letter.len_utf16() as u64;
                    }
                }
            }
            letters
        };
        self.elements().iter().flat_map(texts).map(named).collect()
    }

    /// How many letters of each client can be seen.
    pub(crate) fn letters(&self) -> BTreeMap<u64, usize> {
        let mut letters = BTreeMap::new();
        for text in self.elements().iter().flat_map(texts) {
            for run in text.identity_runs().unwrap() {
                if let TextInsert::Text(text) = run.insert {
                    *letters.entry(run.id.client).or_default() += text.chars().count();
                }
            }
        }
        letters
    }

    pub(crate) fn text(&self) -> String {
        let blocks = self.blocks().into_iter().map(|block| block.text);
        blocks.collect::<Vec<_>>().join("\n")
    }
}

fn texts(block: &XMLElement) -> Vec<XMLText> {
    block
        .iter()
        .filter_map(|child| child.to_xml_text())
        .collect()
}

fn text_of(text: &XMLText) -> String {
    let mut content = String::new();
    for op in text.to_delta() {
        if let TextDeltaOp::Insert {
            insert: TextInsert::Text(text),
            ..
        } = op
        {
            content.push_str(&text);
        }
    }
    content
}

/// Writes parts that are bold or not, each behind the one before.
fn write_formatted(
    tx: &mut TransactionMut<'_>,
    text: &XMLText,
    mut at: u64,
    parts: &[(&str, bool)],
) -> JwstCodecResult<()> {
    for (part, is_bold) in parts {
        let mut text = tx.xml_text(text)?;
        let len = part.encode_utf16().count() as u64;
        text.insert(at, *part)?;
        if *is_bold {
            let bold = Any::Object(Box::default());
            text.format(at, len, TextAttributes::from([("bold".to_owned(), bold)]))?;
        }
        at += len;
    }
    Ok(())
}

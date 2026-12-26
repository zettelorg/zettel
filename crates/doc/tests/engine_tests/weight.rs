//! The memory that a document takes, against what it is said to take.

use zettel_doc::engine::{
    ClientId, DocEngine as _, Edit, Element, Node, NodePath, OctoEngine, Stored, TextRun,
    UpdateWeight, weigh_document, weigh_stored, weigh_update,
};
use zettel_doc::schema::engine_config;

fn client(id: u64) -> ClientId {
    ClientId::new(id).unwrap()
}

fn block(number: usize, letters: usize) -> Node {
    let text = TextRun::new(&"x".repeat(letters));
    let mut block = Element::new("textBlock").with_child(text);
    let id = format!("b{number:010}");
    block.attributes.insert("id".to_owned(), id.into());
    block.into()
}

/// What stays in memory of what `work` makes.
fn kept<T>(work: impl FnOnce() -> T) -> (T, usize) {
    let mut made = None;
    let taken = allocation_counter::measure(|| made = Some(work()));
    (made.unwrap(), usize::try_from(taken.bytes_current).unwrap())
}

/// Neither less than it takes, nor more than `most` times as much.
fn expect_fair(what: &str, said: usize, taken: usize, most: usize) {
    println!("{what}: {taken} bytes, said to be {said}");
    assert!(said >= taken, "{what} takes {taken}, not {said}");
    assert!(
        said <= most * taken,
        "{what} takes only {taken}, not {said}"
    );
}

/// Somebody who changes a document, with each change as an update.
struct Author(OctoEngine, Vec<Vec<u8>>);

impl Author {
    fn new() -> Self {
        Self(
            OctoEngine::create(client(1), engine_config()).unwrap(),
            Vec::new(),
        )
    }

    fn edit(&mut self, edit: &Edit) {
        let update = self.0.edit(self.0.revision(), edit).unwrap();
        self.1.push(update.unwrap());
    }

    fn paste(&mut self, blocks: std::ops::Range<usize>, letters: usize) {
        self.edit(&Edit::Insert {
            parent: NodePath::ROOT,
            index: 0,
            nodes: blocks.map(|number| block(number, letters)).collect(),
        });
    }

    fn replace(&mut self, range: std::ops::Range<usize>, text: &str) {
        let runs = (!text.is_empty()).then(|| TextRun::new(text));
        self.edit(&Edit::ReplaceText {
            text: [0, 0].into(),
            range,
            runs: runs.into_iter().collect(),
        });
    }

    /// Weighs the document of somebody who gets each update, and the same document when it is read again.
    fn expect_fair(&self, what: &str, most_open: usize) {
        let weights = self
            .1
            .iter()
            .map(|update| weigh_update(update).unwrap().bytes);
        let (open, taken) = kept(|| {
            let mut open = OctoEngine::create(client(2), engine_config()).unwrap();
            for update in &self.1 {
                let _ = open.apply_update(update, client(1)).unwrap();
            }
            open
        });
        let said = weights.sum::<usize>() + weigh_stored(&Stored::default()).unwrap();
        expect_fair(
            &format!("{what}, while it was open"),
            said,
            taken,
            most_open,
        );

        let bytes = open.encode_snapshot().unwrap().into_bytes();
        let stored = Stored {
            snapshot: Some(&bytes),
            log: Vec::new(),
        };
        let (_read, taken) =
            kept(|| OctoEngine::load(client(3), &stored, engine_config()).unwrap());
        let said = weigh_stored(&stored).unwrap();
        assert_eq!(weigh_document(&bytes), Some(said));
        expect_fair(&format!("{what}, read"), said, taken, 3);
    }
}

#[test]
fn a_document_takes_about_as_much_as_it_is_said_to() {
    for letters in [1, 40, 200, 2_000] {
        let mut author = Author::new();
        for part in 0..4 {
            author.paste(part * 500..(part + 1) * 500, letters);
        }
        author.expect_fair(&format!("lines of {letters}"), 2);
    }

    let mut author = Author::new();
    author.paste(0..1, 1);
    for _ in 0..3_000 {
        author.replace(0..0, "y");
    }
    author.expect_fair("letters, each before the last one", 3);
}

/// What somebody types becomes one piece, and nobody pays for each letter of it.
#[test]
fn typing_on_costs_its_letters() {
    let mut author = Author::new();
    author.paste(0..1, 1);
    for letter in 1..3_000 {
        author.replace(letter..letter, "y");
    }
    let said: usize = author
        .1
        .iter()
        .filter_map(|update| Some(weigh_update(update)?.bytes))
        .sum();
    assert!(said < 100_000, "{said}");
}

/// A few bytes take a long text apart, and each part is a thing of its own then.
#[test]
fn deleting_every_other_letter_costs_what_is_left() {
    let mut author = Author::new();
    author.paste(0..1, 6_000);
    for letter in 0..3_000 {
        author.replace(letter..letter + 1, "");
    }
    author.expect_fair("a text with holes", 4);
}

#[test]
fn what_is_no_update_has_no_weight() {
    for bytes in [&[9, 9, 9][..], &[], &[0]] {
        assert_eq!(weigh_update(bytes), None, "{bytes:?}");
        assert_eq!(weigh_document(bytes), None, "{bytes:?}");
    }
    let nothing = UpdateWeight {
        bytes: 2,
        adds: false,
    };
    assert_eq!(weigh_update(&[0, 0]), Some(nothing));
}

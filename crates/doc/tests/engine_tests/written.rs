//! Text that the engine has written and takes back.

use std::ops::Range;

use zettel_doc::engine::{
    Applied, DocEngine, Edit, Element, NodePath, OctoEngine, TextRun, UnseenText, Written, written,
};

use crate::documents::{apply, client, empty, everything, loaded};
use crate::fixtures::tree_json;
use crate::peers::Peer;
use crate::plain_text::PlainText as _;

/// A page of the engine with a block for each text, and what it says that it wrote.
fn page(texts: &[&str]) -> (OctoEngine, Vec<Written>) {
    let mut engine = empty(1_000);
    let block = |text: &&str| {
        let block = Element::new("textBlock").with_attribute("id", "same");
        block
            .with_attribute("indent", 1)
            .with_child(TextRun::new(text))
            .into()
    };
    let edit = Edit::Insert {
        parent: NodePath::ROOT,
        index: 0,
        nodes: texts.iter().map(block).collect(),
    };
    let update = engine.edit(engine.revision(), &edit).unwrap().unwrap();
    (engine, written(&update))
}

fn units(text: &Written, range: Range<u64>) -> Vec<Range<u64>> {
    let start = text.letters.start;
    std::iter::once(start + range.start..start + range.end).collect()
}

/// Takes it back, and makes sure that somebody else sees the same.
fn withdraw(engine: &mut OctoEngine, text: &Written, letters: &[Range<u64>]) -> bool {
    let mut other = loaded(Some(&everything(engine)), &[]);
    let Some(update) = engine.withdraw(text, letters).unwrap() else {
        return false;
    };
    let Applied::Changed { unseen, .. } = apply(&mut other, &update) else {
        panic!("it is new");
    };
    assert_eq!(
        unseen,
        Vec::<UnseenText>::new(),
        "nothing dies along with it"
    );
    assert_eq!(
        tree_json(&other.tree().unwrap()),
        tree_json(&engine.tree().unwrap())
    );
    true
}

#[test]
fn only_the_letters_of_one_block_go() {
    let (mut engine, texts) = page(&["one 🔥", "one 🔥", "two"]);
    let letters = texts
        .iter()
        .map(|text| text.letters.end - text.letters.start);
    assert_eq!(letters.collect::<Vec<_>>(), [6, 6, 3]);
    assert!(withdraw(&mut engine, &texts[1], &units(&texts[1], 0..4)));
    assert_eq!(engine.tree().unwrap().plain_text(), "one 🔥\n🔥\ntwo");
    // Nothing of it is there any more.
    assert!(!withdraw(&mut engine, &texts[1], &units(&texts[1], 0..4)));
    // The block goes with its last letters, and what is not of this text does not count.
    let all = 0..texts[2].letters.end + 100;
    assert!(withdraw(&mut engine, &texts[1], std::slice::from_ref(&all)));
    assert_eq!(engine.tree().unwrap().plain_text(), "one 🔥\ntwo");
}

#[test]
fn what_others_have_put_there_stays() {
    let (mut engine, texts) = page(&["one two", "x"]);
    let mut bob = Peer::new(12);
    bob.receive(&everything(&engine));
    bob.text(0).insert(3, "!").unwrap();
    for update in bob.take() {
        let _ = apply(&mut engine, &update);
    }
    assert!(withdraw(&mut engine, &texts[0], &units(&texts[0], 0..7)));
    assert_eq!(engine.tree().unwrap().plain_text(), "!\nx");
}

/// The update that wrote it was not stored, and the page was loaded again without it.
#[test]
fn what_was_never_there_is_not_missed() {
    let (_, texts) = page(&["one"]);
    let mut engine = empty(1_001);
    assert!(!withdraw(&mut engine, &texts[0], &units(&texts[0], 0..3)));
    assert_eq!(texts[0].client, client(1_000));
    assert_eq!(written(&[1, 2, 3]), []);
}

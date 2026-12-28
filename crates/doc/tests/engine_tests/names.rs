//! What a block is called. Browsers keep what they know of a block under its id, a permission to run its
//! scripts for example, so an id is one, whoever writes it.

use y_octo::Any;
use zettel_doc::engine::{OctoEngine, Refusal};

use crate::documents::{apply, block, empty, insert, is_unchanged, loaded, refusal};
use crate::peers::{Peer, merge};

const ANA: u64 = 11;

const NO_IDS: [&str; 4] = ["", "a page/block/hash z", "a/b", "ä"];

/// Ana changes an attribute of the only block, once for each value, and sends that as one update.
fn changes(page: &[u8], name: &str, values: &[Any]) -> Vec<u8> {
    let mut ana = Peer::new(ANA);
    ana.receive(page);
    for value in values {
        ana.block(0).set_attribute(name, value.clone()).unwrap();
    }
    merge(&ana.take())
}

fn text(value: &str) -> Any {
    Any::String(value.to_owned())
}

/// The document as it is while people have it open, and as it is when it has just been loaded.
fn rooms(page: &[u8]) -> [OctoEngine; 3] {
    let mut open = empty(1);
    assert!(!is_unchanged(&apply(&mut open, page)));
    [
        open,
        loaded(None, &[page.to_vec()]),
        loaded(Some(page), &[]),
    ]
}

/// A page with one block, which has an id or has none yet.
fn pages() -> [Vec<u8>; 2] {
    let named = block("words").with_attribute("id", "b1");
    [named, block("words")].map(|block| insert(&mut empty(2), 0, vec![block.into()]))
}

#[test]
fn a_text_that_is_no_id_names_no_block() {
    for page in pages() {
        for no_id in NO_IDS {
            for values in [
                vec![text(no_id)],
                vec![text("b2"), text(no_id)],
                vec![text(no_id), text("b2")],
            ] {
                let update = changes(&page, "id", &values);
                for mut room in rooms(&page) {
                    let refused = refusal(&mut room, &update);
                    assert_eq!(refused, Refusal::Unsupported("an id that is not one"));
                }
            }
        }
    }
}

#[test]
fn a_block_gets_another_id_and_other_attributes_say_what_they_like() {
    let long = "x".repeat(200);
    let given = [
        ("id", text("b2")),
        ("id", text("A.b_c-9")),
        ("id", text(&long)),
        ("id", Any::Null),
        ("alt", text("a page/block/hash z")),
        ("alt", text("")),
    ];
    for page in pages() {
        for (name, value) in &given {
            let update = changes(&page, name, std::slice::from_ref(value));
            for mut room in rooms(&page) {
                assert!(!is_unchanged(&apply(&mut room, &update)), "{name}");
            }
        }
        let long = changes(&page, "id", &[text(&"x".repeat(201))]);
        refusal(&mut loaded(None, std::slice::from_ref(&page)), &long);
    }
}

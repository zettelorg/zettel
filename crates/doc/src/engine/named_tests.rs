use std::collections::BTreeSet;

use zettel_api::BlockId;

use super::names_in;
use crate::engine::{
    AttrValue, ClientId, Config, DocEngine as _, Edit, Element, NodePath, OctoEngine, TextRun,
};

fn ids(ids: &[&str]) -> BTreeSet<BlockId> {
    let ids = ids.iter().map(|id| BlockId::try_from((*id).to_owned()));
    ids.collect::<Result<_, _>>().unwrap()
}

/// **Only what is written as an id counts.** Whoever types the id of a mention as a word, or gives it to something
/// as another attribute, has not written that mention.
#[test]
fn an_update_names_what_it_writes_as_an_id() {
    let mut page =
        OctoEngine::create(ClientId::random(), Config::new(["line", "mention"])).unwrap();
    let mut insert = |node: Element| {
        let edit = Edit::Insert {
            parent: NodePath::ROOT,
            index: 0,
            nodes: vec![node.into()],
        };
        page.edit(page.revision(), &edit).unwrap().unwrap()
    };
    let wanted = ids(&["m-1", "m-2", "m-3"]);
    let typed = insert(Element::new("line").with_child(TextRun::new("m-1")));
    assert_eq!(names_in(&typed, &wanted), ids(&[]));
    let other = insert(Element::new("line").with_attribute("label", "m-1"));
    assert_eq!(names_in(&other, &wanted), ids(&[]));
    let first = insert(Element::new("mention").with_attribute("id", "m-1"));
    assert_eq!(names_in(&first, &wanted), ids(&["m-1"]));
    let unasked = insert(Element::new("mention").with_attribute("id", "m-9"));
    assert_eq!(names_in(&unasked, &wanted), ids(&[]));

    // The same element gets another id.
    let edit = Edit::SetAttribute {
        element: NodePath::from([0]),
        name: "id".to_owned(),
        value: AttrValue::from("m-2"),
    };
    let changed = page.edit(page.revision(), &edit).unwrap().unwrap();
    assert_eq!(names_in(&changed, &wanted), ids(&["m-2"]));
}

#[test]
fn bytes_that_are_no_update_name_nothing() {
    assert_eq!(names_in(&[1, 2, 3], &ids(&["m-1"])), ids(&[]));
}

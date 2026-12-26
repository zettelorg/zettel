use y_octo::{Doc, DocOptions, Value};

use super::{Layout, layout};

/// A document of client 1 with elements that all look the same, each with this many empty texts.
fn document(texts: &[usize]) -> Doc {
    let doc = DocOptions::from_identity(1, String::new()).build();
    let mut root = doc.get_or_create_xml_fragment("default").unwrap();
    for count in texts {
        let mut element = doc.create_xml_element("a").unwrap();
        for _ in 0..*count {
            element.push(doc.create_xml_text().unwrap()).unwrap();
        }
        root.push(element).unwrap();
    }
    doc
}

fn layout_of(doc: &Doc) -> Layout {
    layout(&doc.get_or_create_xml_fragment("default").unwrap())
}

#[test]
fn the_layout_tells_apart_what_looks_the_same() {
    assert_eq!(layout_of(&document(&[1, 1])), layout_of(&document(&[1, 1])));
    assert_ne!(layout_of(&document(&[1, 1])), layout_of(&document(&[1, 2])));

    // The same two elements, inserted the other way round.
    let turned = DocOptions::from_identity(1, String::new()).build();
    let mut root = turned.get_or_create_xml_fragment("default").unwrap();
    for _ in 0..2 {
        root.insert(0, turned.create_xml_element("a").unwrap())
            .unwrap();
    }
    assert_ne!(layout_of(&document(&[0, 0])), layout_of(&turned));
}

#[test]
fn the_layout_tells_equal_letters_apart() {
    let typed = |second_at: u64| {
        let doc = document(&[1]);
        let root = doc.get_or_create_xml_fragment("default").unwrap();
        let element = root
            .get(0)
            .and_then(|value| value.to_xml_element())
            .unwrap();
        let Some(Value::XMLText(mut text)) = element.first_child() else {
            panic!("a text");
        };
        text.insert(0, "x").unwrap();
        text.insert(second_at, "x").unwrap();
        doc
    };
    assert_eq!(layout_of(&typed(1)), layout_of(&typed(1)));
    assert_ne!(layout_of(&typed(1)), layout_of(&typed(0)));
}

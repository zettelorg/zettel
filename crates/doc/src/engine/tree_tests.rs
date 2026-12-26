use super::{Element, Node, Revision, TextRun, Tree, depth, weight};

fn block(children: Vec<Node>) -> Node {
    Node::Element(Element {
        children,
        ..Element::new("block")
    })
}

fn text(text: &str) -> Node {
    TextRun::new(text).into()
}

#[test]
fn plain_text_has_a_line_for_each_element_with_text() {
    let tree = Tree::from(vec![
        block(vec![text("a"), Element::new("mention").into(), text("b")]),
        block(vec![]),
        block(vec![text("")]),
        block(vec![
            block(vec![text("c")]),
            text("d"),
            block(vec![text("e")]),
        ]),
    ]);
    assert_eq!(tree.plain_text(), "ab\nc\nd\ne");
    assert_eq!(Tree::default().plain_text(), "");
}

#[test]
fn text_does_not_count_as_a_level() {
    assert_eq!(depth(&[]), 0);
    assert_eq!(depth(&[text("a")]), 0);
    assert_eq!(
        depth(&[block(vec![]), block(vec![block(vec![text("a")])])]),
        2
    );
}

#[test]
fn weight_grows_with_everything_in_a_node() {
    let small = weight(&[block(vec![text("a")])]);
    assert!(weight(&[block(vec![text(&"a".repeat(1_000))])]) > small + 900);
    let attributed = Element::new("block").with_attribute("a", "x".repeat(1_000));
    assert!(weight(&[attributed.into()]) > 1_000);
}

#[test]
fn a_tree_is_what_it_shows_and_not_when() {
    let read = |children| Tree {
        children,
        revision: Revision::next(),
    };
    let (one, two) = (read(vec![text("a")]), read(vec![text("a")]));
    assert_eq!(one, two);
    assert_ne!(one.revision(), two.revision());
    assert_ne!(one.revision(), Tree::default().revision());
}

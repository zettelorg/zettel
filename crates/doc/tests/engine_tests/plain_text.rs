//! The text of a document, whatever its elements mean.

use zettel_doc::engine::{Element, Node, TextRun, Tree};

pub(crate) trait PlainText {
    /// The text alone. Texts inside the same element follow each other directly, as the two around
    /// a mention do; texts of different elements are on lines of their own.
    fn plain_text(&self) -> String;
}

impl PlainText for Tree {
    fn plain_text(&self) -> String {
        let mut lines = Lines::default();
        lines.append(&self.children);
        lines.text
    }
}

#[derive(Default)]
struct Lines {
    text: String,
    /// Whether the last text belongs to an element other than the next one.
    line_ended: bool,
}

impl Lines {
    fn append(&mut self, siblings: &[Node]) {
        for node in siblings {
            match node {
                Node::Element(element) if element.children.is_empty() => {}
                Node::Element(element) => {
                    self.end_line();
                    self.append(&element.children);
                    self.end_line();
                }
                Node::Text(runs) => self.append_text(runs),
                Node::Foreign => {}
            }
        }
    }

    fn end_line(&mut self) {
        self.line_ended = !self.text.is_empty();
    }

    fn append_text(&mut self, runs: &[TextRun]) {
        for run in runs.iter().filter(|run| !run.text.is_empty()) {
            if std::mem::take(&mut self.line_ended) {
                self.text.push('\n');
            }
            self.text.push_str(&run.text);
        }
    }
}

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

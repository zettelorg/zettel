//! Every word of a note is on its page, in order. The order is written down while the document is made up, and
//! not taken from what is tested.

use super::*;

/// Words that are different everywhere, in the order that they have on the page.
#[derive(Debug, Default)]
struct Written {
    count: usize,
    words: Vec<String>,
    /// While a table is written, those that belong to pictures in its cells.
    later: Option<Vec<String>>,
}

impl Written {
    fn word(&mut self) -> String {
        self.count += 1;
        format!("w{}x", self.count)
    }

    /// One that stands here.
    fn here(&mut self) -> String {
        let word = self.word();
        self.words.push(word.clone());
        word
    }

    fn line(&mut self, looks: &[Shape]) -> Vec<Piece> {
        let pieces = looks.iter().map(|look| {
            if matches!(look, Shape::Break) {
                return Piece::HardBreak;
            }
            // Words next to each other stay apart in any case.
            let text = format!(" {} ", self.here());
            match look {
                Shape::Plain | Shape::Break => run(&text),
                Shape::Red => looks_red(&text),
                Shape::Web => linked(&text, &web("https://a.example/")),
                Shape::Ftp => linked(&text, &web("ftp://a.example/")),
                Shape::Note(kind) => {
                    let note = NoteId::parse("garden").unwrap();
                    linked(&text, &Arc::new(LinkTarget::Note { note, text: *kind }))
                }
                Shape::File => linked(&text, &Arc::new(LinkTarget::File(file("plan.pdf")))),
            }
        });
        pieces.collect()
    }

    fn all(&mut self, nodes: &[Node]) -> Vec<Source> {
        nodes.iter().map(|node| self.block(node)).collect()
    }

    fn block(&mut self, node: &Node) -> Source {
        match node {
            Node::Text(kind, looks, children) => Source::Text(TextBlock {
                kind: kind.clone(),
                line: self.line(looks),
                children: self.all(children),
            }),
            Node::Code => Source::Code(CodeBlock {
                language: None,
                text: format!("{}\n{}", self.here(), self.here()),
            }),
            Node::Divider => Source::Divider,
            Node::File => {
                let name = self.here();
                Source::File(file(&name))
            }
            Node::Image { is_stored, caption } => {
                let before = self.words.len();
                let source = match is_stored {
                    true => ImageSource::Archive(file("dog.jpg")),
                    false => {
                        let url = ExternalUrl::parse("https://a.example/").unwrap();
                        ImageSource::Remote(url)
                    }
                };
                let alt = self.here();
                let caption = self.line(caption);
                if let Some(later) = &mut self.later {
                    later.extend(self.words.split_off(before));
                }
                Source::Image(ImageBlock {
                    caption,
                    ..image(source, &alt)
                })
            }
            Node::Table { caption, rows } => self.table(caption, rows),
        }
    }

    /// The pictures in its cells come after it, with their captions.
    fn table(&mut self, caption: &[Shape], rows: &[Vec<Merged>]) -> Source {
        let caption = self.line(caption);
        let is_outer = self.later.is_none();
        self.later.get_or_insert_default();
        let rows = rows.iter().map(|cells| {
            let cells = cells.iter();
            let cells = cells.map(|(columns, rows, nodes)| cell(self.all(nodes), *columns, *rows));
            TableRow {
                cells: cells.collect(),
            }
        });
        let rows = rows.collect();
        if is_outer {
            self.words.extend(self.later.take().unwrap_or_default());
        }
        Source::Table(Table { caption, rows })
    }
}

/// How many columns and rows a cell covers, and what is in it.
type Merged = (u16, u16, Vec<Node>);

fn looks_red(text: &str) -> Piece {
    looks(text, [Look::Color(Color::from_css("red").unwrap())])
}

fn web(url: &str) -> Arc<LinkTarget> {
    Arc::new(LinkTarget::External(ExternalUrl::parse(url).unwrap()))
}

/// What a piece of a line looks like.
#[derive(Debug, Clone)]
enum Shape {
    Plain,
    Red,
    Break,
    Web,
    Ftp,
    Note(NoteLinkText),
    File,
}

#[derive(Debug, Clone)]
enum Node {
    Text(TextKind, Vec<Shape>, Vec<Node>),
    Code,
    Divider,
    File,
    Image {
        is_stored: bool,
        caption: Vec<Shape>,
    },
    Table {
        caption: Vec<Shape>,
        rows: Vec<Vec<Merged>>,
    },
}

fn shapes(most: usize) -> impl Strategy<Value = Vec<Shape>> {
    let shape = prop::sample::select(vec![
        Shape::Plain,
        Shape::Red,
        Shape::Break,
        Shape::Web,
        Shape::Ftp,
        Shape::Note(NoteLinkText::Title),
        Shape::Note(NoteLinkText::Custom),
        Shape::File,
    ]);
    prop::collection::vec(shape, 0..=most)
}

fn kinds() -> impl Strategy<Value = TextKind> {
    prop::sample::select(vec![
        TextKind::Paragraph,
        TextKind::Heading(Level::Two),
        TextKind::Heading(Level::Six),
        TextKind::Bulleted,
        TextKind::Numbered(Numbering::StartAt(3)),
        TextKind::Numbered(Numbering::Continue),
        TextKind::ToDo(TaskState::Done),
        TextKind::ToDo(TaskState::Custom("doing".to_owned())),
        TextKind::Toggle,
        TextKind::Quote,
        TextKind::Callout(CalloutTone::Tip),
    ])
}

fn nodes() -> impl Strategy<Value = Vec<Node>> {
    let leaf = prop_oneof![
        4 => (kinds(), shapes(3)).prop_map(|(kind, line)| Node::Text(kind, line, Vec::new())),
        1 => Just(Node::Code),
        1 => Just(Node::Divider),
        1 => Just(Node::File),
        1 => (any::<bool>(), shapes(2))
            .prop_map(|(is_stored, caption)| Node::Image { is_stored, caption }),
    ];
    let node = leaf.prop_recursive(6, 48, 4, |inner| {
        let several = prop::collection::vec(inner, 0..4);
        let cell = (1..4_u16, 1..4_u16, several.clone());
        let rows = prop::collection::vec(prop::collection::vec(cell, 0..4), 0..4);
        prop_oneof![
            3 => (kinds(), shapes(3), several)
                .prop_map(|(kind, line, children)| Node::Text(kind, line, children)),
            1 => (shapes(2), rows).prop_map(|(caption, rows)| Node::Table { caption, rows }),
        ]
    });
    prop::collection::vec(node, 0..6)
}

fn line_text(line: &[Inline]) -> String {
    let pieces = line.iter().map(|inline| match inline {
        Inline::Text { text, .. } => text.as_str(),
        Inline::LineBreak => "\n",
        Inline::PageLink { .. } | Inline::Mention { .. } => "",
    });
    pieces.collect()
}

/// The made-up words of a page, as somebody reads it who goes from the top to the bottom.
fn words(blocks: &[Block]) -> Vec<String> {
    let mut text = String::new();
    for block in blocks {
        text.push('\n');
        if let BlockContent::Code { text: name, .. }
        | BlockContent::Image { alt: name, .. }
        | BlockContent::File { name, .. } = &block.content
        {
            text.push_str(name);
        } else if let BlockContent::Table { rows } = &block.content {
            let cells = rows.iter().flat_map(|row| &row.cells);
            let cells: Vec<_> = cells.map(|cell| line_text(&cell.text)).collect();
            text.push_str(&cells.join("\n"));
        } else if let Some((_, line)) = block.content.as_line() {
            text.push_str(&line_text(line));
        }
    }
    let is_made_up = |word: &&str| word.starts_with('w') && word.ends_with('x');
    let words = text.split_whitespace().filter(is_made_up);
    words.map(str::to_owned).collect()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn every_word_is_on_the_page_in_order(nodes in nodes()) {
        let mut written = Written::default();
        let document = Document { blocks: written.all(&nodes) };
        // The parser reads the same words out of it, in whatever order.
        let mut parsed: Vec<_> = document.plain_text().split_whitespace().map(str::to_owned).collect();
        parsed.sort();
        let mut sorted = written.words.clone();
        sorted.sort();
        prop_assert_eq!(parsed, sorted);

        let draft = draft(document.blocks);
        prop_assert_eq!(words(&draft.blocks), written.words);

        // And it is a page: what the editor gets of it is the same.
        let snapshot = zettel_doc::blocks::seed(&draft.blocks);
        prop_assert!(snapshot.is_ok());
    }
}
